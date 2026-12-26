//! Lasting connections to other apps. Each has a link of its own, so one can be taken away without
//! touching the others. What an app gets to hear is the same whichever way it is connected.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::header::{ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS, ACCESS_CONTROL_ALLOW_ORIGIN};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use flate2::{Compress, Compression, FlushCompress};
use hrm_protocol::is_event_name;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::api::{clean_name, explain_missing_device, reading};
use crate::auth::{Session, random_token};
use crate::db;
use crate::discord;
use crate::error::{ApiError, ApiResult};
use crate::hub::{Current, Event};
use crate::{AppState, now_ms, packed, rtc};

const MAX_INTEGRATIONS: i64 = 30;
/// Apps that use the same link at the same time.
const MAX_CONNECTIONS: usize = 20;
const PING_EVERY: Duration = Duration::from_secs(15);
const DEAD_AFTER: Duration = Duration::from_secs(40);
/// An app that does not read what it gets has to go.
const PATIENCE: Duration = Duration::from_secs(10);
const PROTOCOL_VERSION: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    /// Our own binary format, which the libraries in `sdk/` speak. See [`packed`].
    Sdk,
    SdkWebrtc,
    Json,
    Msgpack,
    ZlibStream,
    Webrtc,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Config {
    /// A Stream Deck, which shows a widget. Without one, it gets the default look.
    Deck { widget_id: Option<i64> },
    /// Anything that speaks one of our protocols.
    Custom {
        protocol: Protocol,
        /// Whether it may set off automations.
        signals: bool,
    },
    /// The status in the Discord app on the computer of the server.
    Discord {
        application_id: String,
        details: String,
        state: String,
        /// Show for how long the measurement has been going on.
        elapsed: bool,
    },
}

impl Config {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            Self::Discord { application_id, .. }
                if !(17..=20).contains(&application_id.len())
                    || !application_id.bytes().all(|byte| byte.is_ascii_digit()) =>
            {
                Err("The application ID is a number with 17 to 20 digits.")
            }
            Self::Discord { details, state, .. } if details.trim().is_empty() && state.trim().is_empty() => {
                Err("Write something for the first or the second line.")
            }
            Self::Discord { details, state, .. } if details.len() > 128 || state.len() > 128 => {
                Err("Each line can hold up to 128 characters.")
            }
            _ => Ok(()),
        }
    }

    pub fn takes_signals(&self) -> bool {
        matches!(self, Self::Deck { .. } | Self::Custom { signals: true, .. })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Integration {
    pub id: i64,
    pub name: String,
    pub enabled: bool,
    /// Whoever knows it can follow the heart rate, so it is part of the link and stays secret.
    pub token: String,
    pub device_id: Option<i64>,
    pub config: Config,
}

// Who is there

#[derive(Clone, Debug, Default, Serialize)]
struct Link {
    connected: usize,
    error: Option<String>,
}

#[derive(Default)]
pub struct Links(Arc<Mutex<HashMap<i64, Link>>>);

impl Links {
    fn lock(&self) -> MutexGuard<'_, HashMap<i64, Link>> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn is_connected(&self, id: i64) -> bool {
        self.lock().get(&id).is_some_and(|link| link.connected > 0)
    }

    fn is_full(&self, id: i64) -> bool {
        self.lock().get(&id).is_some_and(|link| link.connected >= MAX_CONNECTIONS)
    }
}

/// Counts as connected until it is dropped.
pub struct Connected {
    state: AppState,
    id: i64,
}

impl Connected {
    pub fn new(state: &AppState, id: i64) -> Self {
        let link = Link { connected: 1, error: None };
        state
            .links
            .lock()
            .entry(id)
            .and_modify(|known| *known = Link { connected: known.connected + 1, error: None })
            .or_insert(link);
        state.hub.send(Event::IntegrationsChanged);
        Self { state: state.clone(), id }
    }
}

impl Drop for Connected {
    fn drop(&mut self) {
        if let Some(link) = self.state.links.lock().get_mut(&self.id) {
            link.connected -= 1;
        }
        self.state.hub.send(Event::IntegrationsChanged);
    }
}

/// Tell the dashboard what went wrong, but not over and over again.
pub fn report(state: &AppState, id: i64, error: Option<String>) {
    let is_news = {
        let mut links = state.links.lock();
        let link = links.entry(id).or_default();
        let is_news = link.error != error;
        link.error = error;
        is_news
    };
    if is_news {
        state.hub.send(Event::IntegrationsChanged);
    }
}

// Talking to apps

/// Carry a conversation with an app, whatever lies in between. Ends when either side hangs up.
pub async fn converse(
    state: AppState,
    mut integration: Integration,
    outbox: mpsc::Sender<Value>,
    mut inbox: mpsc::Receiver<Value>,
) {
    let mut events = state.hub.subscribe();
    let id = integration.id;
    let _connected = Connected::new(&state, id);
    let mut messages = greeting(&state, &integration);
    loop {
        for message in messages.drain(..) {
            if !matches!(tokio::time::timeout(PATIENCE, outbox.send(message)).await, Ok(Ok(()))) {
                return;
            }
        }
        let watches = |device_id: i64, active: bool| integration.device_id.map_or(active, |wanted| wanted == device_id);
        tokio::select! {
            message = inbox.recv() => match message {
                Some(message) => messages.extend(answer(&state, &integration, &message)),
                None => return,
            },
            event = events.recv() => match event {
                Ok(Event::Sample { device_id, current, active }) if watches(device_id, active) => {
                    messages.push(describe(&state, device_id, current));
                }
                Ok(Event::Idle { device_id, was_active }) if watches(device_id, was_active) => {
                    messages.push(json!({ "type": "idle" }));
                }
                Ok(Event::Sent { integration_id, name, text }) if integration_id == id => {
                    messages.push(json!({ "type": "event", "name": *name, "text": *text }));
                }
                Ok(Event::SettingsChanged | Event::IntegrationsEdited) | Err(RecvError::Lagged(_)) => {
                    let token = integration.token.clone();
                    let latest = state.db.call(move |db| db::integration_by_token(db, &token)).await.ok().flatten();
                    match latest {
                        Some(latest) if latest.config == integration.config => integration = latest,
                        // Deleted, switched off or meant for something else now.
                        _ => return,
                    }
                    messages = greeting(&state, &integration);
                }
                Ok(_) => {}
                Err(RecvError::Closed) => return,
            },
        }
    }
}

fn greeting(state: &AppState, integration: &Integration) -> Vec<Value> {
    let settings = state.settings();
    let hello = json!({
        "type": "hello",
        "version": PROTOCOL_VERSION,
        "name": integration.name,
        "zones": settings.zones,
        "alert_low": settings.alert_low,
        "alert_high": settings.alert_high,
    });
    let now = match state.hub.current(integration.device_id) {
        Some((device_id, current)) => describe(state, device_id, current),
        None => json!({ "type": "idle" }),
    };
    vec![hello, now]
}

/// A reading with everything worked out, so that apps do not need to know about zones.
fn describe(state: &AppState, device_id: i64, current: Current) -> Value {
    let zones = &state.settings().zones;
    let reading = reading(state, device_id, current);
    let mut message = json!(reading);
    message["type"] = "reading".into();
    message["percent"] =
        ((u32::from(reading.bpm) * 100 + u32::from(zones.max_hr) / 2) / u32::from(zones.max_hr)).into();
    message["zone_name"] = zones.name(reading.zone).into();
    message["zone_color"] = zones.color(reading.zone).into();
    message
}

fn answer(state: &AppState, integration: &Integration, message: &Value) -> Option<Value> {
    let problem = |text: &str| Some(json!({ "type": "error", "message": text }));
    match message["type"].as_str() {
        Some("ping") => Some(json!({ "type": "pong" })),
        Some("signal") => match message["name"].as_str() {
            _ if !integration.config.takes_signals() => problem("This integration may not send signals."),
            Some(name) if is_event_name(name) => match signal(state, integration.id, name) {
                true => None,
                false => problem("Too many signals at once. Slow down."),
            },
            _ => problem("A signal needs a name of up to 32 lowercase letters, digits and dashes."),
        },
        _ => problem("Expected a signal or ping message."),
    }
}

/// Let automations know. Returns false when there are too many.
pub fn signal(state: &AppState, integration_id: i64, name: &str) -> bool {
    // Widgets use their own IDs in there.
    let allowed = state.triggers.allows(-integration_id);
    if allowed {
        state.hub.send(Event::Signalled { integration_id, name: name.into() });
    }
    allowed
}

// WebSockets

enum Encoder {
    Packed,
    /// For what lies in between and only lets text through.
    PackedText,
    Json,
    Msgpack,
    /// All messages are one long stream, which makes similar ones tiny.
    Zlib(Box<Compress>),
}

impl Encoder {
    fn new(protocol: Protocol, as_text: bool) -> Option<Self> {
        match protocol {
            Protocol::Sdk if as_text => Some(Self::PackedText),
            Protocol::Sdk => Some(Self::Packed),
            Protocol::Json => Some(Self::Json),
            Protocol::Msgpack => Some(Self::Msgpack),
            Protocol::ZlibStream => Some(Self::Zlib(Box::new(Compress::new(Compression::default(), true)))),
            Protocol::Webrtc | Protocol::SdkWebrtc => None,
        }
    }

    fn encode(&mut self, message: &Value) -> Option<Message> {
        match self {
            Self::Packed => return packed::pack(message).map(|frame| Message::Binary(frame.into())),
            Self::PackedText => return packed::pack(message).map(|frame| Message::text(packed::to_base91(&frame))),
            _ => {}
        }
        let text = message.to_string();
        match self {
            Self::Packed | Self::PackedText => None,
            Self::Json => Some(Message::text(text)),
            Self::Msgpack => rmp_serde::to_vec(message).ok().map(|bytes| Message::Binary(bytes.into())),
            Self::Zlib(stream) => {
                let mut left = text.as_bytes();
                let mut bytes = Vec::with_capacity(256);
                loop {
                    let before = stream.total_in();
                    stream.compress_vec(left, &mut bytes, FlushCompress::Sync).ok()?;
                    left = &left[(stream.total_in() - before) as usize..];
                    // Room to spare means that everything was flushed.
                    if left.is_empty() && bytes.len() < bytes.capacity() {
                        return Some(Message::Binary(bytes.into()));
                    }
                    bytes.reserve(256);
                }
            }
        }
    }
}

/// Whatever is not readable gets the usual answer to nonsense.
fn decode(protocol: Protocol, message: &Message) -> Value {
    let read = match message {
        Message::Text(text) if protocol == Protocol::Sdk => {
            packed::from_base91(text).and_then(|frame| packed::unpack(&frame))
        }
        Message::Binary(frame) if protocol == Protocol::Sdk => packed::unpack(frame),
        Message::Text(text) => serde_json::from_str(text).ok(),
        Message::Binary(bytes) => rmp_serde::from_slice(bytes).ok(),
        _ => None,
    };
    read.unwrap_or_default()
}

/// Find the integration behind a link and the protocol it was set up for.
async fn custom(state: &AppState, token: String) -> ApiResult<(Integration, Protocol)> {
    let found = state.db.call(move |db| db::integration_by_token(db, &token)).await?;
    let integration = found.ok_or_else(|| ApiError::not_found("integration"))?;
    if state.links.is_full(integration.id) {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "Too many apps use this link at once."));
    }
    match integration.config {
        Config::Custom { protocol, .. } => Ok((integration, protocol)),
        _ => Err(ApiError::bad_request("This integration does not take connections.")),
    }
}

#[derive(Deserialize)]
pub struct Wishes {
    /// Send the frames of the SDK protocol as text.
    text: Option<String>,
}

pub async fn websocket(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Query(wishes): Query<Wishes>,
    upgrade: WebSocketUpgrade,
) -> ApiResult<Response> {
    let (integration, protocol) = custom(&state, token).await?;
    let encoder = Encoder::new(protocol, wishes.text.is_some())
        .ok_or_else(|| ApiError::bad_request("This integration uses WebRTC. Send your offer to /rtc/… instead."))?;
    let upgrade = upgrade.max_message_size(16 * 1024).max_frame_size(16 * 1024);
    Ok(upgrade.on_upgrade(move |socket| over_websocket(state, integration, protocol, encoder, socket)))
}

async fn over_websocket(
    state: AppState,
    integration: Integration,
    protocol: Protocol,
    mut encoder: Encoder,
    mut socket: WebSocket,
) {
    let (outbox, mut outgoing) = mpsc::channel(16);
    let (incoming, inbox) = mpsc::channel(16);
    tokio::spawn(converse(state, integration, outbox, inbox));
    let mut ping = tokio::time::interval(PING_EVERY);
    let mut last_heard = Instant::now();
    loop {
        tokio::select! {
            message = outgoing.recv() => {
                let Some(message) = message.and_then(|message| encoder.encode(&message)) else {
                    let _ = socket.send(Message::Close(None)).await;
                    return;
                };
                if !matches!(tokio::time::timeout(PATIENCE, socket.send(message)).await, Ok(Ok(()))) {
                    return;
                }
            }
            message = socket.recv() => match message {
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(message)) => {
                    last_heard = Instant::now();
                    if matches!(message, Message::Text(_) | Message::Binary(_))
                        && incoming.try_send(decode(protocol, &message)).is_err()
                    {
                        return;
                    }
                }
            },
            _ = ping.tick() => {
                if last_heard.elapsed() > DEAD_AFTER || socket.send(Message::Ping(Default::default())).await.is_err() {
                    return;
                }
            }
        }
    }
}

/// Take a WebRTC offer and answer it. Readings then arrive on every data channel that the app opens.
pub async fn webrtc(State(state): State<AppState>, Path(token): Path<String>, offer: String) -> ApiResult<Response> {
    let (integration, protocol) = custom(&state, token).await?;
    let wire = match protocol {
        Protocol::Webrtc => rtc::JSON,
        Protocol::SdkWebrtc => rtc::PACKED,
        _ => {
            let hint = "This integration uses WebSockets. Connect to /ws/integration/… instead.";
            return Err(ApiError::bad_request(hint));
        }
    };
    let (outbox, outgoing) = mpsc::channel(16);
    let (incoming, inbox) = mpsc::channel(16);
    let answer =
        rtc::accept(&offer, state.options.listen, wire, outgoing, incoming).await.map_err(ApiError::bad_request)?;
    tokio::spawn(converse(state, integration, outbox, inbox));
    Ok((StatusCode::CREATED, [("Content-Type", "application/sdp")], answer).into_response())
}

/// Let web pages from anywhere send an offer: knowing the link is the permission. This also goes for
/// errors, or the page would only learn that something failed.
pub async fn allow_any_page(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    headers.insert(ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("POST"));
    headers.insert(ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("content-type"));
    response
}

// Discord

/// Keep the Discord statuses going that are switched on.
pub async fn run_integrations(state: AppState) {
    let mut events = state.hub.subscribe();
    let mut running: HashMap<i64, (Integration, JoinHandle<()>)> = HashMap::new();
    loop {
        if let Ok(all) = state.db.call(|db| db::integrations(db)).await {
            let wanted: HashMap<i64, Integration> = all
                .into_iter()
                .filter(|one| one.enabled && matches!(one.config, Config::Discord { .. }))
                .map(|one| (one.id, one))
                .collect();
            running.retain(|id, (current, task)| {
                let stays = wanted.get(id) == Some(current);
                if !stays {
                    // Discord removes the status once the connection is gone.
                    task.abort();
                    report(&state, *id, None);
                }
                stays
            });
            for (id, integration) in wanted {
                running
                    .entry(id)
                    .or_insert_with(|| (integration.clone(), tokio::spawn(discord::run(state.clone(), integration))));
            }
        }
        loop {
            match events.recv().await {
                Ok(Event::IntegrationsEdited) | Err(RecvError::Lagged(_)) => break,
                Err(RecvError::Closed) => return,
                Ok(_) => {}
            }
        }
    }
}

// API

pub async fn list(State(state): State<AppState>, _: Session) -> ApiResult<Json<Vec<Value>>> {
    let integrations = state.db.call(|db| db::integrations(db)).await?;
    let links = state.links.lock();
    let view = |integration: Integration| {
        let link = links.get(&integration.id).cloned().unwrap_or_default();
        let mut view = json!(integration);
        view["connected"] = link.connected.into();
        view["error"] = link.error.into();
        view
    };
    Ok(Json(integrations.into_iter().map(view).collect()))
}

#[derive(Deserialize)]
pub struct IntegrationRequest {
    name: String,
    enabled: bool,
    device_id: Option<i64>,
    config: Config,
}

impl IntegrationRequest {
    fn check(self) -> ApiResult<(String, bool, Option<i64>, String)> {
        self.config.validate().map_err(ApiError::bad_request)?;
        let config = serde_json::to_string(&self.config).map_err(ApiError::internal)?;
        Ok((clean_name(&self.name)?, self.enabled, self.device_id, config))
    }
}

pub async fn create(
    State(state): State<AppState>,
    _: Session,
    Json(body): Json<IntegrationRequest>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let (name, enabled, device_id, config) = body.check()?;
    let token = random_token();
    let id = state
        .db
        .call(move |db| {
            if db.query_row("SELECT count(*) FROM integrations", [], |row| row.get::<_, i64>(0))? >= MAX_INTEGRATIONS {
                return Ok(Err(ApiError::bad_request("There can be at most 30 integrations.")));
            }
            let inserted = explain_missing_device(db.execute(
                "INSERT INTO integrations (name, enabled, token, device_id, config) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![name, enabled, token, device_id, config],
            ))?;
            Ok(inserted.map(|_| db.last_insert_rowid()).ok_or_else(|| ApiError::not_found("device")))
        })
        .await??;
    state.hub.send(Event::IntegrationsEdited);
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

pub async fn update(
    State(state): State<AppState>,
    _: Session,
    Path(id): Path<i64>,
    Json(body): Json<IntegrationRequest>,
) -> ApiResult<StatusCode> {
    let (name, enabled, device_id, config) = body.check()?;
    let updated = state
        .db
        .call(move |db| {
            explain_missing_device(db.execute(
                "UPDATE integrations SET name = ?1, enabled = ?2, device_id = ?3, config = ?4 WHERE id = ?5",
                params![name, enabled, device_id, config, id],
            ))
        })
        .await?;
    match updated {
        None => Err(ApiError::not_found("device")),
        Some(changed) => edited(&state, changed),
    }
}

/// Give it a new link. Whoever uses the old one is out.
pub async fn rotate(State(state): State<AppState>, _: Session, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    let token = random_token();
    let query = "UPDATE integrations SET token = ?1 WHERE id = ?2";
    edited(&state, state.db.call(move |db| db.execute(query, params![token, id])).await?)
}

pub async fn delete(State(state): State<AppState>, _: Session, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    edited(&state, state.db.call(move |db| db.execute("DELETE FROM integrations WHERE id = ?1", [id])).await?)
}

fn edited(state: &AppState, changed: usize) -> ApiResult<StatusCode> {
    if changed == 0 {
        return Err(ApiError::not_found("integration"));
    }
    state.hub.send(Event::IntegrationsEdited);
    Ok(StatusCode::NO_CONTENT)
}

/// Seconds since the epoch, for apps that count up from there.
pub fn now_s() -> i64 {
    now_ms() / 1000
}

#[cfg(test)]
mod tests {
    use flate2::{Decompress, FlushDecompress};

    use super::*;

    #[test]
    fn messages_survive_a_compressed_stream() {
        let mut encoder = Encoder::new(Protocol::ZlibStream, false).unwrap();
        let mut reader = Decompress::new(true);
        let long = "x1y2".repeat(3000);
        let mut sizes = Vec::new();
        for text in ["one", "two", "two", &long] {
            let message = json!({ "type": "reading", "text": text });
            let Some(Message::Binary(bytes)) = encoder.encode(&message) else { panic!("not binary") };
            let mut plain = Vec::with_capacity(20_000);
            reader.decompress_vec(&bytes, &mut plain, FlushDecompress::Sync).unwrap();
            assert_eq!(serde_json::from_slice::<Value>(&plain).unwrap(), message);
            sizes.push(bytes.len());
        }
        assert!(sizes[2] < 15, "a repeated message should shrink to almost nothing: {sizes:?}");
    }

    #[test]
    fn discord_needs_an_application() {
        let config = |id: &str, details: &str| Config::Discord {
            application_id: id.into(),
            details: details.into(),
            state: String::new(),
            elapsed: true,
        };
        assert!(config("123456789012345678", "{bpm} BPM").validate().is_ok());
        assert!(config("12345", "{bpm} BPM").validate().is_err());
        assert!(config("123456789012345678", " ").validate().is_err());
    }
}
