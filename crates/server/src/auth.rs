//! Passwords, tokens, sessions, pairing codes and brute-force protection.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use axum::extract::{ConnectInfo, FromRequestParts, Request, State};
use axum::http::header::{COOKIE, HOST, ORIGIN};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use crate::error::{ApiError, ApiResult};
use crate::{AppState, now_ms};

pub const SESSION_COOKIE: &str = "hrm_session";
pub const SESSION_DAYS: i64 = 30;
pub const PAIRING_TTL: Duration = Duration::from_secs(5 * 60);
pub const MIN_PASSWORD: usize = 10;
const MAX_PASSWORD: usize = 256;
const PAIRING_ATTEMPTS: u8 = 5;
const LOGIN_ATTEMPTS: u32 = 10;
const LOGIN_WINDOW: Duration = Duration::from_secs(5 * 60);

pub type TokenHash = [u8; 32];

/// 256 random bits, hex encoded.
pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the operating system has no randomness left to give");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Tokens carry full entropy, so a plain fast hash is enough to store them.
pub fn hash_token(token: &str) -> TokenHash {
    Sha256::digest(token.as_bytes()).into()
}

fn argon2() -> Argon2<'static> {
    Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::default())
}

fn hash_password_blocking(password: &str) -> ApiResult<String> {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(ApiError::internal)?;
    let salt = SaltString::encode_b64(&salt).map_err(ApiError::internal)?;
    Ok(argon2().hash_password(password.as_bytes(), &salt).map_err(ApiError::internal)?.to_string())
}

/// Each hash takes 19 MiB, so cap how many run at once.
static HASHING: Semaphore = Semaphore::const_new(2);

pub async fn hash_password(password: String) -> ApiResult<String> {
    let _permit = HASHING.acquire().await.map_err(ApiError::internal)?;
    tokio::task::spawn_blocking(move || hash_password_blocking(&password)).await?
}

/// Check a password. Pass `None` when the account does not exist: the work is done anyway so
/// that response times do not reveal which usernames are real.
pub async fn verify_password(password: String, stored: Option<String>) -> ApiResult<bool> {
    static DUMMY: LazyLock<String> =
        LazyLock::new(|| hash_password_blocking("not a real password").unwrap_or_default());

    let _permit = HASHING.acquire().await.map_err(ApiError::internal)?;
    Ok(tokio::task::spawn_blocking(move || {
        let exists = stored.is_some();
        let hash = stored.unwrap_or_else(|| DUMMY.clone());
        let matches =
            PasswordHash::new(&hash).is_ok_and(|hash| argon2().verify_password(password.as_bytes(), &hash).is_ok());
        matches && exists
    })
    .await?)
}

pub fn check_new_password(password: &str) -> ApiResult<()> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(ApiError::bad_request(format!("Use at least {MIN_PASSWORD} characters for the password.")));
    }
    if password.len() > MAX_PASSWORD {
        return Err(ApiError::bad_request("That password is too long."));
    }
    Ok(())
}

/// Counts failed logins per address.
#[derive(Default)]
pub struct LoginLimiter(Mutex<HashMap<IpAddr, (u32, Instant)>>);

impl LoginLimiter {
    /// Take one attempt from the budget. Counted before the password check, so that parallel
    /// requests cannot all slip through on the same remaining attempt.
    pub fn take(&self, ip: IpAddr) -> ApiResult<()> {
        let mut attempts = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        attempts.retain(|_, (_, since)| since.elapsed() < LOGIN_WINDOW);
        let (count, _) = attempts.entry(bucket(ip)).or_insert((0, Instant::now()));
        if *count >= LOGIN_ATTEMPTS {
            return Err(ApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "Too many attempts. Wait five minutes and try again.",
            ));
        }
        *count += 1;
        Ok(())
    }

    pub fn reset(&self, ip: IpAddr) {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(&bucket(ip));
    }
}

/// One IPv6 customer owns a whole /64, so count it as a single address.
fn bucket(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from(u128::from(v6) & !u128::from(u64::MAX))),
        v4 => v4,
    }
}

/// The address of whoever is calling.
pub struct ClientIp(pub IpAddr);

impl FromRequestParts<AppState> for ClientIp {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        if state.options.behind_proxy {
            // Only the last entry was written by our own proxy; the client can forge the rest.
            let forwarded = parts
                .headers
                .get_all("x-forwarded-for")
                .iter()
                .next_back()
                .and_then(|value| value.to_str().ok()?.rsplit(',').next()?.trim().parse().ok());
            if let Some(ip) = forwarded {
                return Ok(Self(ip));
            }
        }
        let ConnectInfo(address) =
            ConnectInfo::<SocketAddr>::from_request_parts(parts, state).await.map_err(ApiError::internal)?;
        Ok(Self(address.ip()))
    }
}

/// The code currently shown on the dashboard.
#[derive(Default)]
pub struct Pairing(Mutex<Option<PairingCode>>);

struct PairingCode {
    code: String,
    expires: Instant,
    attempts_left: u8,
}

impl Pairing {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<PairingCode>> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Issue a fresh six-digit code, replacing any earlier one.
    pub fn start(&self) -> String {
        // Rejection sampling keeps every code equally likely.
        let number = loop {
            let mut bytes = [0u8; 4];
            getrandom::fill(&mut bytes).expect("the operating system has no randomness left to give");
            let value = u32::from_le_bytes(bytes);
            if value < u32::MAX - u32::MAX % 1_000_000 {
                break value % 1_000_000;
            }
        };
        let code = format!("{number:06}");
        *self.lock() = Some(PairingCode {
            code: code.clone(),
            expires: Instant::now() + PAIRING_TTL,
            attempts_left: PAIRING_ATTEMPTS,
        });
        code
    }

    pub fn cancel(&self) {
        *self.lock() = None;
    }

    /// Use up the code. A handful of wrong guesses burns it, which makes brute force pointless.
    pub fn redeem(&self, attempt: &str) -> bool {
        let mut slot = self.lock();
        let Some(pairing) = slot.as_mut() else { return false };
        if pairing.expires < Instant::now() {
            *slot = None;
            return false;
        }
        if pairing.code == attempt {
            *slot = None;
            return true;
        }
        pairing.attempts_left -= 1;
        if pairing.attempts_left == 0 {
            *slot = None;
        }
        false
    }
}

/// Create a session and return its token.
pub async fn create_session(state: &AppState) -> ApiResult<String> {
    let token = random_token();
    let hash = hash_token(&token);
    let expires_at = now_ms() + SESSION_DAYS * 86_400_000;
    state
        .db
        .call(move |db| db.execute("INSERT INTO sessions (token_hash, expires_at) VALUES (?1, ?2)", (hash, expires_at)))
        .await?;
    Ok(token)
}

pub fn session_cookie(state: &AppState, token: &str, max_age_s: i64) -> String {
    let secure = if state.options.behind_proxy { "; Secure" } else { "" };
    format!("{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age_s}{secure}")
}

/// Proof that the request comes from the signed-in owner.
#[derive(Clone, Copy)]
pub struct Session(pub TokenHash);

impl FromRequestParts<AppState> for Session {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let token = parts
            .headers
            .get_all(COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(';'))
            .find_map(|pair| pair.trim().strip_prefix(SESSION_COOKIE)?.strip_prefix('='))
            .ok_or_else(ApiError::unauthorized)?;
        let hash = hash_token(token);
        let now = now_ms();
        let known = state
            .db
            .call(move |db| {
                db.query_row(
                    "SELECT 1 FROM sessions WHERE token_hash = ?1 AND expires_at > ?2",
                    (hash, now),
                    |_| Ok(()),
                )
                .optional()
            })
            .await?;
        known.map(|()| Self(hash)).ok_or_else(ApiError::unauthorized)
    }
}

/// Whether the browser says this request comes from one of our own pages.
pub fn is_same_origin(headers: &HeaderMap) -> Option<bool> {
    let origin = headers.get(ORIGIN)?;
    let host = headers.get(HOST).and_then(|host| host.to_str().ok());
    let origin = origin.to_str().ok().and_then(|origin| origin.split_once("://"));
    Some(matches!((origin, host), (Some((_, origin)), Some(host)) if origin.eq_ignore_ascii_case(host)))
}

/// Refuse state changes started by other websites. `SameSite` alone does not cover pages
/// served from another port of the same machine.
pub async fn reject_cross_site(State(_): State<AppState>, request: Request, next: Next) -> Result<Response, ApiError> {
    let read_only = matches!(*request.method(), Method::GET | Method::HEAD);
    if !read_only && is_same_origin(request.headers()) == Some(false) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Cross-site request refused."));
    }
    Ok(next.run(request).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_codes_work_once() {
        let pairing = Pairing::default();
        let code = pairing.start();
        assert_eq!(code.len(), 6);
        assert!(pairing.redeem(&code));
        assert!(!pairing.redeem(&code));
    }

    #[test]
    fn wrong_guesses_burn_the_pairing_code() {
        let pairing = Pairing::default();
        let code = pairing.start();
        for _ in 0..PAIRING_ATTEMPTS {
            assert!(!pairing.redeem("nope"));
        }
        assert!(!pairing.redeem(&code));
    }

    #[test]
    fn login_attempts_are_limited_per_network() {
        let limiter = LoginLimiter::default();
        let first: IpAddr = "2001:db8::1".parse().unwrap();
        let neighbour: IpAddr = "2001:db8::2".parse().unwrap();
        let stranger: IpAddr = "2001:db8:1::1".parse().unwrap();
        for _ in 0..LOGIN_ATTEMPTS {
            limiter.take(first).unwrap();
        }
        assert!(limiter.take(neighbour).is_err());
        assert!(limiter.take(stranger).is_ok());
        limiter.reset(first);
        assert!(limiter.take(neighbour).is_ok());
    }

    #[test]
    fn origin_must_match_host_including_port() {
        let check = |origin: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(HOST, "localhost:7373".parse().unwrap());
            headers.insert(ORIGIN, origin.parse().unwrap());
            is_same_origin(&headers)
        };
        assert_eq!(check("http://localhost:7373"), Some(true));
        assert_eq!(check("http://localhost:3000"), Some(false));
        assert_eq!(check("null"), Some(false));
        assert_eq!(is_same_origin(&HeaderMap::new()), None);
    }
}
