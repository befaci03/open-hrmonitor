//! Passwords, tokens, sessions, pairing codes and brute-force protection.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::{LazyLock, Mutex, Once};
use std::time::{Duration, Instant};

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use axum::extract::{ConnectInfo, FromRequestParts, Request, State};
use axum::http::header::{COOKIE, HOST, ORIGIN};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use crate::error::{ApiError, ApiResult};
use crate::{AppState, network, now_ms};

pub const SESSION_COOKIE: &str = "hrm_session";
pub const SESSION_DAYS: i64 = 30;
pub const PAIRING_TTL: Duration = Duration::from_secs(5 * 60);
pub const MIN_PASSWORD: usize = 10;
const MAX_PASSWORD: usize = 256;
const PAIRING_ATTEMPTS: u8 = 5;
const LOGIN_ATTEMPTS: u32 = 10;
/// For everybody together, in case someone has many addresses or found a way to fake them.
const ALL_LOGIN_ATTEMPTS: u32 = 200;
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

/// Something only this server and the device can work out. See `api::prove`.
pub fn proof(token_hash: &[u8], nonce: &str) -> String {
    let digest = Sha256::new().chain_update(token_hash).chain_update(nonce.to_ascii_lowercase()).finalize();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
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

/// Long enough, and still among the first things anyone would try.
const COMMON_PASSWORDS: [&str; 12] = [
    "password",
    "motdepasse",
    "azertyuiop",
    "qwertyuiop",
    "qwertzuiop",
    "1234567890",
    "0123456789",
    "iloveyou",
    "heartrate",
    "hrmonitor",
    "letmein",
    "administrator",
];

pub fn check_new_password(password: &str, username: &str) -> ApiResult<()> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(ApiError::bad_request(format!("Use at least {MIN_PASSWORD} characters for the password.")));
    }
    if password.len() > MAX_PASSWORD {
        return Err(ApiError::bad_request("That password is too long."));
    }
    // What is left once the well-known parts are gone has to be worth something.
    let mut rest = password.to_lowercase();
    for known in COMMON_PASSWORDS.into_iter().chain([username.to_lowercase().as_str()]) {
        if known.chars().count() >= 3 {
            rest = rest.replace(known, "");
        }
    }
    let distinct = rest.chars().collect::<std::collections::HashSet<_>>().len();
    if distinct < 5 {
        return Err(ApiError::bad_request("That password is too easy to guess. A few random words work well."));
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
        let everyone: u32 = attempts.values().map(|(count, _)| count).sum();
        let (count, _) = attempts.entry(bucket(ip)).or_insert((0, Instant::now()));
        if *count >= LOGIN_ATTEMPTS || everyone >= ALL_LOGIN_ATTEMPTS {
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

/// Who is calling, and how. Reverse proxies speak for others, so their word only counts when they
/// run on this computer, or when the owner said that there is one.
#[derive(Clone, Copy, Debug)]
pub struct Caller {
    pub ip: IpAddr,
    /// Whether the browser used HTTPS, as far as we can tell.
    pub secure: bool,
    /// A proxy that we do not trust passed this request on.
    pub ignored_proxy: Option<IpAddr>,
}

impl Caller {
    fn new(peer: IpAddr, headers: &HeaderMap, behind_proxy: bool) -> Self {
        let direct = Self { ip: peer, secure: false, ignored_proxy: None };
        // Only the last entry was written by our own proxy; the client can forge the rest.
        let last = |name: &str| {
            let value = headers.get_all(name).iter().next_back()?.to_str().ok()?;
            Some(value.rsplit(',').next()?.trim().to_owned())
        };
        let Some(forwarded) = last("x-forwarded-for") else { return direct };
        let trusted = peer.to_canonical().is_loopback() || (behind_proxy && network::is_nearby(peer));
        if !trusted {
            return Self { ignored_proxy: Some(peer), ..direct };
        }
        let secure = last("x-forwarded-proto").map_or(behind_proxy, |scheme| scheme.eq_ignore_ascii_case("https"));
        Self { ip: forwarded.parse().unwrap_or(peer), secure, ignored_proxy: None }
    }

    pub fn is_nearby(&self) -> bool {
        network::is_nearby(self.ip)
    }
}

impl FromRequestParts<AppState> for Caller {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ApiResult<Self> {
        let ConnectInfo(address) =
            ConnectInfo::<SocketAddr>::from_request_parts(parts, state).await.map_err(ApiError::internal)?;
        Ok(Self::new(address.ip(), &parts.headers, state.options.behind_proxy))
    }
}

/// Forwarding our port on a router is easily done, and would send the password and all readings
/// across the internet in plain text. Turn such visitors away instead of hoping for the best.
pub async fn refuse_plain_internet(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    // This looks at the actual connection. A proxy is nearby and vouches for its visitors.
    if state.options.allow_public_http || network::is_nearby(peer.ip()) {
        return next.run(request).await;
    }
    static WARNED: Once = Once::new();
    WARNED.call_once(|| {
        tracing::warn!(
            "refused {} because it came from the internet without HTTPS. Is port {} forwarded on your router? \
             See \"Using it away from home\" in the README",
            peer.ip(),
            state.options.listen.port(),
        );
    });
    let message = "This server only answers on its own network. To use it from elsewhere, connect through a VPN \
                   or an HTTPS reverse proxy.";
    ApiError::new(StatusCode::FORBIDDEN, message).into_response()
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

/// `secure` must match how the page was opened: browsers drop secure cookies that arrive over HTTP,
/// which looks like a sign-in that silently fails.
pub fn session_cookie(token: &str, max_age_s: i64, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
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

pub const CROSS_SITE: &str =
    "Cross-site request refused. If this server is behind a reverse proxy, the proxy has to pass on the Host header.";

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
        return Err(ApiError::new(StatusCode::FORBIDDEN, CROSS_SITE));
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
    fn many_addresses_do_not_mean_many_attempts() {
        let limiter = LoginLimiter::default();
        let refused = (0..1000u32).filter(|n| limiter.take(IpAddr::V4((0x0a00_0000 + n).into())).is_err()).count();
        assert_eq!(refused, 1000 - ALL_LOGIN_ATTEMPTS as usize);
    }

    #[test]
    fn passwords_need_some_substance() {
        for bad in
            ["short", "aaaaaaaaaaaaa", "Password1234", "1234567890", "yuki-yuki-yuki", "motdepasse1!", "abababababab"]
        {
            assert!(check_new_password(bad, "yuki").is_err(), "{bad}");
        }
        for good in ["correct horse battery", "Tr0ub4dor&3x", "pâte à crêpes"] {
            assert!(check_new_password(good, "yuki").is_ok(), "{good}");
        }
    }

    #[test]
    fn only_known_proxies_speak_for_others() {
        let call = |peer: &str, behind_proxy, forwarded: &[(&'static str, &str)]| {
            let mut headers = HeaderMap::new();
            for (name, value) in forwarded {
                headers.append(*name, value.parse().unwrap());
            }
            let caller = Caller::new(peer.parse().unwrap(), &headers, behind_proxy);
            (caller.ip.to_string(), caller.secure, caller.ignored_proxy.is_some())
        };
        let forwarded = [("x-forwarded-for", "6.6.6.6, 203.0.113.7"), ("x-forwarded-proto", "https")];
        let visitor = ("203.0.113.7".to_owned(), true, false);
        assert_eq!(call("127.0.0.1", false, &forwarded), visitor, "a tunnel on this computer works without the flag");
        assert_eq!(call("172.17.0.2", true, &forwarded), visitor, "a proxy in a container needs it");
        assert_eq!(call("172.17.0.2", false, &forwarded), ("172.17.0.2".to_owned(), false, true));
        assert_eq!(
            call("203.0.113.9", true, &forwarded),
            ("203.0.113.9".to_owned(), false, true),
            "strangers never count"
        );
        assert_eq!(
            call("192.168.1.4", true, &[]),
            ("192.168.1.4".to_owned(), false, false),
            "past the proxy, no HTTPS"
        );
        assert_eq!(call("127.0.0.1", true, &forwarded[..1]), visitor, "the flag stands in for a missing scheme");
        assert!(!call("127.0.0.1", true, &[forwarded[0], ("x-forwarded-proto", "http")]).1);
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
