//! JSON API behind the dashboard, plus the read-only widget endpoints.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::http::header::{ACCESS_CONTROL_ALLOW_ORIGIN, CONTENT_DISPOSITION, CONTENT_TYPE, SET_COOKIE};
use axum::response::{IntoResponse, Response};
use hrm_protocol::{Reading, ResolvedWidget, WidgetConfig, is_event_name};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::auth::{self, Caller, Session};
use crate::db::{self, Device, History, Measurement, Settings, Summary, Widget};
use crate::error::{ApiError, ApiResult};
use crate::hub::{Current, Event};
use crate::integrations::signal;
use crate::{AppState, network, now_ms};

const MAX_NAME: usize = 64;

/// Tidy up a user-supplied name, or explain why it cannot be used.
pub fn clean_name(name: &str) -> ApiResult<String> {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).collect();
    match name.chars().count() {
        0 => Err(ApiError::bad_request("Enter a name.")),
        1..=MAX_NAME => Ok(name),
        _ => Err(ApiError::bad_request(format!("Names can be at most {MAX_NAME} characters."))),
    }
}

pub async fn unknown_route() -> ApiError {
    ApiError::not_found("endpoint")
}

// Account

pub async fn status(State(state): State<AppState>, session: Option<Session>) -> ApiResult<Json<Value>> {
    let owner = state.db.call(|db| db::owner(db)).await?;
    Ok(Json(json!({
        "setup_required": owner.is_none(),
        "username": session.and(owner).map(|(username, _)| username),
        "version": env!("CARGO_PKG_VERSION"),
    })))
}

impl axum::extract::OptionalFromRequestParts<AppState> for Session {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut axum::http::request::Parts, state: &AppState) -> ApiResult<Option<Self>> {
        match <Self as axum::extract::FromRequestParts<AppState>>::from_request_parts(parts, state).await {
            Ok(session) => Ok(Some(session)),
            Err(error) if error.status == StatusCode::UNAUTHORIZED => Ok(None),
            Err(error) => Err(error),
        }
    }
}

#[derive(Deserialize)]
pub struct SetupRequest {
    token: String,
    username: String,
    password: String,
}

pub async fn setup(
    State(state): State<AppState>,
    caller: Caller,
    Json(body): Json<SetupRequest>,
) -> ApiResult<Response> {
    if state.setup_token().is_none_or(|expected| expected != body.token) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "This setup link is not valid. Use the one printed in the server's terminal.",
        ));
    }
    let username = clean_name(&body.username)?;
    auth::check_new_password(&body.password, &username)?;
    let hash = auth::hash_password(body.password).await?;
    if !state.db.call(move |db| db::create_owner(db, &username, &hash)).await? {
        return Err(ApiError::new(StatusCode::CONFLICT, "An account already exists. Sign in instead."));
    }
    *state.setup_token.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    tracing::info!("account created");
    signed_in(&state, caller).await
}

#[derive(Deserialize)]
pub struct LoginRequest {
    username: String,
    password: String,
}

pub async fn login(
    State(state): State<AppState>,
    caller: Caller,
    Json(body): Json<LoginRequest>,
) -> ApiResult<Response> {
    let ip = caller.ip;
    state.logins.take(ip)?;
    let stored = state
        .db
        .call(|db| db::owner(db))
        .await?
        .and_then(|(username, hash)| (username == body.username.trim()).then_some(hash));
    if !auth::verify_password(body.password, stored).await? {
        tracing::warn!("failed login from {ip}");
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Wrong username or password."));
    }
    state.logins.reset(ip);
    signed_in(&state, caller).await
}

async fn signed_in(state: &AppState, caller: Caller) -> ApiResult<Response> {
    let token = auth::create_session(state).await?;
    let cookie = auth::session_cookie(&token, auth::SESSION_DAYS * 86_400, caller.secure);
    Ok((StatusCode::NO_CONTENT, [(SET_COOKIE, cookie)]).into_response())
}

pub async fn logout(State(state): State<AppState>, caller: Caller, Session(hash): Session) -> ApiResult<Response> {
    state.db.call(move |db| db.execute("DELETE FROM sessions WHERE token_hash = ?1", [hash])).await?;
    state.hub.send(Event::SessionEnded(hash));
    Ok((StatusCode::NO_CONTENT, [(SET_COOKIE, auth::session_cookie("", 0, caller.secure))]).into_response())
}

#[derive(Deserialize)]
pub struct PasswordRequest {
    current: String,
    new: String,
}

/// Change the password and sign out every other browser.
pub async fn change_password(
    State(state): State<AppState>,
    Session(session): Session,
    Caller { ip, .. }: Caller,
    Json(body): Json<PasswordRequest>,
) -> ApiResult<StatusCode> {
    state.logins.take(ip)?;
    let (username, stored) = state.db.call(|db| db::owner(db)).await?.unzip();
    auth::check_new_password(&body.new, username.as_deref().unwrap_or_default())?;
    if !auth::verify_password(body.current, stored).await? {
        return Err(ApiError::bad_request("The current password is wrong."));
    }
    state.logins.reset(ip);
    let hash = auth::hash_password(body.new).await?;
    state
        .db
        .call(move |db| {
            db.execute("UPDATE owner SET password_hash = ?1", [hash])?;
            db.execute("DELETE FROM sessions WHERE token_hash <> ?1", [session])
        })
        .await?;
    state.hub.send(Event::OtherSessionsEnded(session));
    Ok(StatusCode::NO_CONTENT)
}

/// Sign out every other browser, for example after using a friend's computer.
pub async fn end_other_sessions(State(state): State<AppState>, Session(session): Session) -> ApiResult<StatusCode> {
    state.db.call(move |db| db.execute("DELETE FROM sessions WHERE token_hash <> ?1", [session])).await?;
    state.hub.send(Event::OtherSessionsEnded(session));
    Ok(StatusCode::NO_CONTENT)
}

/// Which addresses devices and other computers can use.
///
/// `problems` lists what looks wrong with the setup, judging by how this very request got here.
pub async fn network(State(state): State<AppState>, caller: Caller, _: Session) -> Json<Value> {
    let mut problems = Vec::new();
    if let Some(proxy) = caller.ignored_proxy {
        problems.push(format!(
            "Requests come through a proxy at {proxy} that this server does not trust, so everyone shares one login \
             limit. If the proxy is yours, start the server with --behind-proxy."
        ));
    }
    if !caller.secure && !caller.is_nearby() {
        problems.push(
            "You opened this dashboard over the internet without HTTPS. Anyone on the way can read your password and \
             your heart rate. Set up HTTPS, then change your password."
                .to_owned(),
        );
    }
    let listen = state.options.listen;
    Json(json!({
        "addresses": network::reachable_addresses(listen),
        "problems": problems,
        "local_only": listen.ip().is_loopback() && !state.options.behind_proxy,
    }))
}

// Settings

pub async fn get_settings(State(state): State<AppState>, _: Session) -> Json<Settings> {
    Json(state.settings().as_ref().clone())
}

pub async fn put_settings(
    State(state): State<AppState>,
    _: Session,
    Json(settings): Json<Settings>,
) -> ApiResult<StatusCode> {
    settings.validate().map_err(ApiError::bad_request)?;
    state.apply_settings(settings).await?;
    Ok(StatusCode::NO_CONTENT)
}

// Devices

#[derive(Serialize)]
pub struct DeviceView {
    #[serde(flatten)]
    device: Device,
    online: bool,
    /// Whether readings are coming in. A device can be connected and still have nothing to say.
    measuring: bool,
    battery: Option<u8>,
    charging: bool,
}

pub async fn list_devices(State(state): State<AppState>, _: Session) -> ApiResult<Json<Vec<DeviceView>>> {
    let devices = state.db.call(|db| db::devices(db)).await?;
    let view = |device: Device| {
        let battery = state.hub.battery(device.id);
        DeviceView {
            online: state.hub.is_online(device.id),
            measuring: state.hub.is_measuring(device.id),
            battery: battery.map(|battery| battery.percent),
            charging: battery.is_some_and(|battery| battery.charging),
            device,
        }
    };
    Ok(Json(devices.into_iter().map(view).collect()))
}

#[derive(Deserialize)]
pub struct ProofRequest {
    device: i64,
    nonce: String,
}

/// Show a device that this is the server it was paired with, before it sends its token to a new address.
///
/// Both sides know the hash of the token. The nonce has a fixed length, so an answer says nothing about
/// the answer to any other question.
pub async fn prove(State(state): State<AppState>, Query(body): Query<ProofRequest>) -> ApiResult<Json<Value>> {
    if body.nonce.len() != 32 || !body.nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(ApiError::bad_request("The nonce must be 32 hexadecimal digits."));
    }
    let hash = state.db.call(move |db| db::device_token_hash(db, body.device)).await?;
    // Do not tell strangers which devices exist: an unknown one gets an answer that is merely wrong.
    let hash = hash.unwrap_or_else(|| auth::hash_token(&auth::random_token()).to_vec());
    Ok(Json(json!({ "proof": auth::proof(&hash, &body.nonce) })))
}

#[derive(Deserialize)]
pub struct RenameRequest {
    name: String,
}

pub async fn rename_device(
    State(state): State<AppState>,
    _: Session,
    Path(id): Path<i64>,
    Json(body): Json<RenameRequest>,
) -> ApiResult<StatusCode> {
    let name = clean_name(&body.name)?;
    match state.db.call(move |db| db.execute("UPDATE devices SET name = ?1 WHERE id = ?2", params![name, id])).await? {
        0 => Err(ApiError::not_found("device")),
        _ => {
            state.hub.send(Event::DevicesChanged);
            Ok(StatusCode::NO_CONTENT)
        }
    }
}

/// Remove a device, its token and its readings.
pub async fn delete_device(State(state): State<AppState>, _: Session, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    // Its readings would go along with it, but all at once, and that can take seconds.
    db::delete_samples(&state.db, Some(id), i64::MAX).await?;
    if state.db.call(move |db| db.execute("DELETE FROM devices WHERE id = ?1", [id])).await? == 0 {
        return Err(ApiError::not_found("device"));
    }
    state.hub.send(Event::DeviceRevoked(id));
    state.hub.forget(id);
    let mut settings = state.settings().as_ref().clone();
    if settings.preferred_device == Some(id) {
        settings.preferred_device = None;
        state.apply_settings(settings).await?;
    } else {
        // Widgets pinned to this device just fell back to "any device".
        state.hub.send(Event::SettingsChanged);
    }
    state.hub.send(Event::DevicesChanged);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn start_pairing(State(state): State<AppState>, _: Session) -> Json<Value> {
    Json(json!({ "code": state.pairing.start(), "expires_in_s": auth::PAIRING_TTL.as_secs() }))
}

pub async fn cancel_pairing(State(state): State<AppState>, _: Session) -> StatusCode {
    state.pairing.cancel();
    StatusCode::NO_CONTENT
}

// Widgets

#[derive(Deserialize)]
pub struct WidgetRequest {
    name: String,
    device_id: Option<i64>,
    #[serde(default)]
    config: WidgetConfig,
}

impl WidgetRequest {
    fn check(self) -> ApiResult<(String, Option<i64>, String)> {
        self.config.validate().map_err(ApiError::bad_request)?;
        let config = serde_json::to_string(&self.config).map_err(ApiError::internal)?;
        Ok((clean_name(&self.name)?, self.device_id, config))
    }
}

/// A foreign key failure here means the chosen device was removed in the meantime.
pub fn explain_missing_device(result: rusqlite::Result<usize>) -> rusqlite::Result<Option<usize>> {
    match result {
        Err(error) if error.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) => Ok(None),
        other => other.map(Some),
    }
}

pub async fn list_widgets(State(state): State<AppState>, _: Session) -> ApiResult<Json<Vec<Widget>>> {
    Ok(Json(state.db.call(|db| db::widgets(db)).await?))
}

pub async fn create_widget(
    State(state): State<AppState>,
    _: Session,
    Json(body): Json<WidgetRequest>,
) -> ApiResult<(StatusCode, Json<Widget>)> {
    let (name, device_id, config) = body.check()?;
    let (token, hook_token) = (auth::random_token(), auth::random_token());
    let widget = state
        .db
        .call(move |db| {
            let inserted = explain_missing_device(db.execute(
                "INSERT INTO widgets (name, token, hook_token, device_id, config, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![name, token, hook_token, device_id, config, now_ms()],
            ))?;
            match inserted {
                Some(_) => db::widget_by_id(db, db.last_insert_rowid()),
                None => Ok(None),
            }
        })
        .await?
        .ok_or_else(|| ApiError::not_found("device"))?;
    Ok((StatusCode::CREATED, Json(widget)))
}

pub async fn update_widget(
    State(state): State<AppState>,
    _: Session,
    Path(id): Path<i64>,
    Json(body): Json<WidgetRequest>,
) -> ApiResult<StatusCode> {
    let (name, device_id, config) = body.check()?;
    let updated = state
        .db
        .call(move |db| {
            explain_missing_device(db.execute(
                "UPDATE widgets SET name = ?1, device_id = ?2, config = ?3 WHERE id = ?4",
                params![name, device_id, config, id],
            ))
        })
        .await?;
    match updated {
        None => Err(ApiError::not_found("device")),
        Some(0) => Err(ApiError::not_found("widget")),
        Some(_) => {
            state.hub.send(Event::WidgetChanged(id));
            Ok(StatusCode::NO_CONTENT)
        }
    }
}

pub async fn delete_widget(State(state): State<AppState>, _: Session, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    if state.db.call(move |db| db.execute("DELETE FROM widgets WHERE id = ?1", [id])).await? == 0 {
        return Err(ApiError::not_found("widget"));
    }
    state.hub.send(Event::WidgetChanged(id));
    Ok(StatusCode::NO_CONTENT)
}

/// Turn a configuration into what viewers would draw, without saving it.
pub async fn preview_widget(
    State(state): State<AppState>,
    _: Session,
    Json(config): Json<WidgetConfig>,
) -> ApiResult<Json<ResolvedWidget>> {
    config.validate().map_err(ApiError::bad_request)?;
    Ok(Json(config.resolve(state.settings().zones.clone())))
}

/// Replace the widget link and the trigger link. The old ones stop working immediately.
pub async fn rotate_widget(State(state): State<AppState>, _: Session, Path(id): Path<i64>) -> ApiResult<Json<Widget>> {
    let (token, hook_token) = (auth::random_token(), auth::random_token());
    let widget = state
        .db
        .call(move |db| {
            db.execute("UPDATE widgets SET token = ?1, hook_token = ?2 WHERE id = ?3", params![token, hook_token, id])?;
            db::widget_by_id(db, id)
        })
        .await?
        .ok_or_else(|| ApiError::not_found("widget"))?;
    state.hub.send(Event::WidgetChanged(id));
    Ok(Json(widget))
}

/// What to show for a source, with zones and alerts worked out.
pub fn reading(state: &AppState, device_id: i64, current: Current) -> Reading {
    let settings = state.settings();
    Reading {
        bpm: current.bpm,
        zone: settings.zones.zone(current.bpm),
        alert: settings.alert(current.bpm),
        age_ms: (now_ms() - current.ts).max(0),
        device_id,
        min: current.min,
        avg: current.avg,
        max: current.max,
        hrv: current.hrv,
        battery: current.battery,
    }
}

/// Current reading of a widget, or `None` when there is nothing recent enough to show.
async fn widget_reading(state: &AppState, token: String) -> ApiResult<Option<Reading>> {
    let widget =
        state.db.call(move |db| db::widget_by_token(db, &token)).await?.ok_or_else(|| ApiError::not_found("widget"))?;
    Ok(state
        .hub
        .current(widget.device_id)
        .map(|(device_id, current)| reading(state, device_id, current))
        .filter(|reading| reading.age_ms <= i64::from(widget.config.stale_after_s) * 1000))
}

pub async fn widget_json(State(state): State<AppState>, Path(token): Path<String>) -> ApiResult<Response> {
    let reading = match widget_reading(&state, token).await? {
        Some(reading) => json!(reading),
        None => json!({ "bpm": null }),
    };
    // Any page may read this: knowing the link is the permission.
    Ok(([(ACCESS_CONTROL_ALLOW_ORIGIN, "*")], Json(reading)).into_response())
}

/// Plain number for chat bots and OBS text sources. Empty when offline.
pub async fn widget_text(State(state): State<AppState>, Path(token): Path<String>) -> ApiResult<Response> {
    let text = widget_reading(&state, token).await?.map(|reading| reading.bpm.to_string()).unwrap_or_default();
    Ok(([(ACCESS_CONTROL_ALLOW_ORIGIN, "*")], text).into_response())
}

/// Keeps a chat bot that ran wild from drowning a widget in events.
#[derive(Default)]
pub struct TriggerLimiter(Mutex<HashMap<i64, (u32, Instant)>>);

impl TriggerLimiter {
    const PER_SECOND: u32 = 20;

    pub fn allows(&self, widget_id: i64) -> bool {
        let mut recent = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        recent.retain(|_, (_, since)| since.elapsed() < Duration::from_secs(1));
        let (count, _) = recent.entry(widget_id).or_insert((0, Instant::now()));
        *count += 1;
        *count <= Self::PER_SECOND
    }
}

/// Play the animations of a widget that wait for an event. Takes GET as well as POST, because plenty
/// of chat bots and stream tools can do nothing but open an address.
pub async fn trigger(
    State(state): State<AppState>,
    Path((token, name)): Path<(String, String)>,
) -> ApiResult<Response> {
    let name = name.trim().to_ascii_lowercase();
    if !is_event_name(&name) {
        return Err(ApiError::bad_request("Event names can hold up to 32 letters, digits and dashes."));
    }
    let find = move |db: &mut rusqlite::Connection| match db::widget_by_hook(db, &token)? {
        Some(id) => Ok((Some(id), None)),
        None => Ok((None, db::integration_by_token(db, &token)?)),
    };
    let allowed = match state.db.call(find).await? {
        (Some(widget_id), _) => {
            let allowed = state.triggers.allows(widget_id);
            if allowed {
                state.hub.send(Event::Triggered { widget_id, name: name.into() });
            }
            allowed
        }
        (None, Some(integration)) if integration.config.takes_signals() => signal(&state, integration.id, &name),
        _ => return Err(ApiError::not_found("widget")),
    };
    if !allowed {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "Too many events at once. Slow down."));
    }
    Ok((StatusCode::NO_CONTENT, [(ACCESS_CONTROL_ALLOW_ORIGIN, "*")]).into_response())
}

// History

#[derive(Deserialize)]
pub struct HistoryQuery {
    #[serde(default = "HistoryQuery::default_minutes")]
    minutes: i64,
    device_id: Option<i64>,
    /// Instead of the last minutes.
    from: Option<i64>,
    to: Option<i64>,
}

/// A stretch of time, in milliseconds since 1970.
#[derive(Clone, Copy, Deserialize)]
pub struct Span {
    from: i64,
    to: i64,
}

impl Span {
    fn check(self) -> ApiResult<Self> {
        match self.to.checked_sub(self.from) {
            Some(1..=MAX_SPAN_MS) if self.from >= 0 => Ok(self),
            _ => Err(ApiError::bad_request("Ask for a time span of up to one year.")),
        }
    }
}

const MAX_SPAN_MS: i64 = 527_040 * 60_000;

impl HistoryQuery {
    fn default_minutes() -> i64 {
        10
    }
}

pub async fn history(
    State(state): State<AppState>,
    _: Session,
    Query(query): Query<HistoryQuery>,
) -> ApiResult<Json<History>> {
    if !(1..=527_040).contains(&query.minutes) {
        return Err(ApiError::bad_request("Ask for between one minute and one year of history."));
    }
    let now = now_ms();
    let Span { from, to } = match (query.from, query.to) {
        (Some(from), Some(to)) => Span { from, to }.check()?,
        _ => Span { from: now - query.minutes * 60_000, to: now },
    };
    let settings = state.settings();
    Ok(Json(state.db.read(move |db| db::history(db, query.device_id, from, to, 600, &settings.zones)).await?))
}

#[derive(Deserialize)]
pub struct DaysQuery {
    /// When each day begins, separated by commas, and where the last one ends. Only the browser knows the
    /// time zone and when the clocks change.
    starts: String,
}

pub async fn days(
    State(state): State<AppState>,
    _: Session,
    Query(query): Query<DaysQuery>,
) -> ApiResult<Json<Vec<Summary>>> {
    let bad = || ApiError::bad_request("Ask for up to 62 days in order.");
    let starts: Vec<i64> = query.starts.split(',').map(str::parse).collect::<Result<_, _>>().map_err(|_| bad())?;
    if !(2..=63).contains(&starts.len()) || !starts.is_sorted_by(|a, b| a < b) {
        return Err(bad());
    }
    Span { from: starts[0], to: starts[starts.len() - 1] }.check()?;
    let settings = state.settings();
    Ok(Json(state.db.read(move |db| db::days(db, &starts, settings.session_gap_ms(), &settings.zones)).await?))
}

pub async fn measurements(
    State(state): State<AppState>,
    _: Session,
    Query(span): Query<Span>,
) -> ApiResult<Json<Vec<Measurement>>> {
    let Span { from, to } = span.check()?;
    let settings = state.settings();
    let find =
        move |db: &mut rusqlite::Connection| db::measurements(db, from, to, settings.session_gap_ms(), &settings.zones);
    Ok(Json(state.db.read(find).await?))
}

#[derive(Deserialize)]
pub struct MeasurementQuery {
    device_id: i64,
    from: i64,
    to: i64,
}

/// Delete one session, for example because the sensor was all over the place.
pub async fn delete_measurement(
    State(state): State<AppState>,
    _: Session,
    Query(query): Query<MeasurementQuery>,
) -> ApiResult<StatusCode> {
    let Span { from, to } = Span { from: query.from, to: query.to }.check()?;
    let remove = "DELETE FROM samples WHERE device_id = ?1 AND ts BETWEEN ?2 AND ?3";
    match state.db.call(move |db| db.execute(remove, [query.device_id, from, to])).await? {
        0 => Err(ApiError::not_found("session")),
        _ => Ok(StatusCode::NO_CONTENT),
    }
}

pub async fn clear_history(State(state): State<AppState>, _: Session) -> ApiResult<StatusCode> {
    state.db.call(|db| db.execute("DELETE FROM samples", [])).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Everything, or only a part of it.
#[derive(Deserialize)]
pub struct ExportQuery {
    #[serde(default)]
    from: i64,
    to: Option<i64>,
    device_id: Option<i64>,
}

pub async fn export_csv(
    State(state): State<AppState>,
    _: Session,
    Query(query): Query<ExportQuery>,
) -> ApiResult<Response> {
    let reader = state.db.open_reader()?;
    let (sender, receiver) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(8);

    tokio::task::spawn_blocking(move || {
        let export = || -> rusqlite::Result<()> {
            let mut statement = reader.prepare(
                "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', ts / 1000.0, 'unixepoch'), device_id, kind, bpm
                 FROM samples JOIN devices ON devices.id = device_id
                 WHERE ts BETWEEN ?1 AND ?2 AND (?3 IS NULL OR device_id = ?3) ORDER BY ts",
            )?;
            let mut rows =
                statement.query(rusqlite::params![query.from, query.to.unwrap_or(i64::MAX), query.device_id])?;
            let mut chunk = String::from("time,device_id,device_kind,bpm\n");
            while let Some(row) = rows.next()? {
                let (time, device, kind, bpm): (String, i64, String, u16) = row.try_into()?;
                chunk.push_str(&format!("{time},{device},{kind},{bpm}\n"));
                if chunk.len() > 32 * 1024 && sender.blocking_send(Ok(std::mem::take(&mut chunk).into())).is_err() {
                    return Ok(()); // The download was cancelled.
                }
            }
            let _ = sender.blocking_send(Ok(chunk.into()));
            Ok(())
        };
        if let Err(error) = export() {
            tracing::error!("export failed: {error}");
            // Break the stream so the browser reports a failed download, not a short file.
            let _ = sender.blocking_send(Err(std::io::Error::other("export failed")));
        }
    });

    Ok((
        [(CONTENT_TYPE, "text/csv; charset=utf-8"), (CONTENT_DISPOSITION, "attachment; filename=\"heart-rate.csv\"")],
        Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(receiver)),
    )
        .into_response())
}
