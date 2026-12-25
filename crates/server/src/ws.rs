//! WebSocket endpoints: devices push readings in, dashboards and widgets get them out.

use std::time::{Duration, Instant};

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use hrm_protocol::{
    BPM_RANGE, DeviceMessage, DeviceReply, ErrorCode, MAX_HISTORY_BATCH, RecentPoint, Sample, ViewerEvent,
    ViewerMessage, is_event_name,
};
use rusqlite::params;
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::broadcast::error::RecvError;

use crate::api::{clean_name, reading};
use crate::auth::{self, Session, TokenHash};
use crate::db::{self, Widget};
use crate::error::{ApiError, ApiResult};
use crate::hub::{Battery, Event};
use crate::integrations::{Connected, signal};
use crate::{AppState, now_ms, pictures};

const AUTH_TIMEOUT: Duration = Duration::from_secs(10);
const PING_EVERY: Duration = Duration::from_secs(15);
const DEAD_AFTER: Duration = Duration::from_secs(40);
/// Fits a full `history` batch with room to spare.
const MAX_MESSAGE: usize = 128 * 1024;

fn limits(upgrade: WebSocketUpgrade) -> WebSocketUpgrade {
    upgrade.max_message_size(MAX_MESSAGE).max_frame_size(MAX_MESSAGE)
}

/// Send a message. An error means the peer is gone and the session should end.
async fn send(socket: &mut WebSocket, message: &impl Serialize) -> Result<(), axum::Error> {
    let text = serde_json::to_string(message).map_err(axum::Error::new)?;
    socket.send(Message::Text(text.into())).await
}

/// Wait for the first message, which has to say who is connecting.
async fn first_message<T: DeserializeOwned>(socket: &mut WebSocket) -> Option<T> {
    let deadline = tokio::time::sleep(AUTH_TIMEOUT);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            () = &mut deadline => return None,
            message = socket.recv() => match message?.ok()? {
                Message::Text(text) => return serde_json::from_str(&text).ok(),
                Message::Ping(_) | Message::Pong(_) => {}
                _ => return None,
            },
        }
    }
}

// Devices

pub async fn device(State(state): State<AppState>, upgrade: WebSocketUpgrade) -> Response {
    // No Origin check: devices prove themselves with a token, never with a cookie.
    limits(upgrade).on_upgrade(move |socket| device_session(state, socket))
}

async fn device_session(state: AppState, mut socket: WebSocket) {
    // Subscribe before looking up the token, so a revocation in between is not missed.
    let mut events = state.hub.subscribe();

    let Some(hello) = first_message::<DeviceMessage>(&mut socket).await else {
        let error =
            DeviceReply::Error { code: ErrorCode::BadMessage, message: "Start with a pair or auth message.".into() };
        let _ = send(&mut socket, &error).await;
        return;
    };
    let reply = greet_device(&state, hello).await;
    let sent = send(&mut socket, &reply).await;
    let (DeviceReply::Paired { device_id, .. } | DeviceReply::Ready { device_id }, Ok(())) = (reply, sent) else {
        return;
    };

    let _online = state.hub.connect(device_id);
    let mut ping = tokio::time::interval(PING_EVERY);
    let mut last_heard = Instant::now();

    loop {
        tokio::select! {
            message = socket.recv() => {
                let Some(Ok(message)) = message else { break };
                last_heard = Instant::now();
                match message {
                    Message::Text(text) => {
                        let reply = handle_device_message(&state, device_id, &text).await;
                        if let Some(reply) = reply && send(&mut socket, &reply).await.is_err() {
                            break;
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            event = events.recv() => {
                let revoked = match event {
                    Ok(Event::DeviceRevoked(id)) => id == device_id,
                    // We may have missed our own revocation. Check instead of guessing.
                    Err(RecvError::Lagged(_)) => !device_exists(&state, device_id).await,
                    Ok(_) => false,
                    Err(RecvError::Closed) => break,
                };
                if revoked {
                    let _ = send(&mut socket, &unauthorized_device()).await;
                    break;
                }
            }
            _ = ping.tick() => {
                if last_heard.elapsed() > DEAD_AFTER
                    || socket.send(Message::Ping(Default::default())).await.is_err()
                    || send(&mut socket, &DeviceReply::Alive).await.is_err()
                {
                    break;
                }
            }
        }
    }

    let _ = state
        .db
        .call(move |db| db.execute("UPDATE devices SET last_seen = ?1 WHERE id = ?2", params![now_ms(), device_id]))
        .await;
}

fn unauthorized_device() -> DeviceReply {
    DeviceReply::Error {
        code: ErrorCode::Unauthorized,
        message: "This device is no longer paired. Pair it again from the dashboard.".into(),
    }
}

async fn device_exists(state: &AppState, device_id: i64) -> bool {
    state
        .db
        .call(move |db| db.prepare("SELECT 1 FROM devices WHERE id = ?1")?.exists([device_id]))
        .await
        .unwrap_or(false)
}

async fn greet_device(state: &AppState, hello: DeviceMessage) -> DeviceReply {
    let result = match hello {
        DeviceMessage::Pair { code, name, kind, model } => {
            if !state.pairing.redeem(code.trim()) {
                return DeviceReply::Error {
                    code: ErrorCode::BadCode,
                    message: "Wrong or expired code. Get a new one from the dashboard.".into(),
                };
            }
            let name = clean_name(&name).unwrap_or_else(|_| "Unnamed device".into());
            let model = clean_name(&model).unwrap_or_default();
            let token = auth::random_token();
            let hash = auth::hash_token(&token);
            state.db.call(move |db| db::insert_device(db, &name, kind, &model, &hash, now_ms())).await.map(
                |device_id| {
                    tracing::info!("paired device {device_id}");
                    DeviceReply::Paired { device_id, token }
                },
            )
        }
        DeviceMessage::Auth { token } => {
            let hash = auth::hash_token(&token);
            state
                .db
                .call(move |db| db::device_by_token(db, &hash))
                .await
                .map(|id| id.map_or_else(unauthorized_device, |device_id| DeviceReply::Ready { device_id }))
        }
        _ => return unauthorized_device(),
    };
    result.unwrap_or_else(internal_device_error)
}

fn internal_device_error(error: ApiError) -> DeviceReply {
    DeviceReply::Error { code: ErrorCode::Internal, message: error.message }
}

async fn handle_device_message(state: &AppState, device_id: i64, text: &str) -> Option<DeviceReply> {
    match serde_json::from_str(text) {
        Ok(DeviceMessage::Hr { bpm, rr }) => {
            // Sensors report 0 while searching for a pulse. That is normal, so just skip it.
            if !BPM_RANGE.contains(&bpm) {
                return None;
            }
            let sample = Sample { ts: now_ms(), bpm };
            store_samples(state, device_id, vec![sample], &rr).await.err().map(internal_device_error)
        }
        Ok(DeviceMessage::Status { battery, charging }) => {
            state.hub.set_battery(device_id, Battery { percent: battery.min(100), charging });
            None
        }
        Ok(DeviceMessage::History { mut samples }) => {
            if samples.len() > MAX_HISTORY_BATCH {
                return Some(DeviceReply::Error {
                    code: ErrorCode::BadMessage,
                    message: format!("Send at most {MAX_HISTORY_BATCH} samples at a time."),
                });
            }
            let now = now_ms();
            samples.retain(|sample| BPM_RANGE.contains(&sample.bpm) && (0..=now).contains(&sample.ts));
            samples.sort_by_key(|sample| sample.ts);
            Some(match store_samples(state, device_id, samples, &[]).await {
                Ok(accepted) => DeviceReply::Ack { accepted },
                Err(error) => internal_device_error(error),
            })
        }
        Ok(DeviceMessage::Idle) => {
            state.hub.idle(device_id);
            None
        }
        Ok(DeviceMessage::Pair { .. } | DeviceMessage::Auth { .. }) | Err(_) => Some(DeviceReply::Error {
            code: ErrorCode::BadMessage,
            message: "Expected an hr, history, status or idle message.".into(),
        }),
    }
}

/// Persist sorted samples and put the most recent one on air. Returns how many are safe with us.
async fn store_samples(state: &AppState, device_id: i64, samples: Vec<Sample>, beats: &[u16]) -> ApiResult<usize> {
    let count = samples.len();
    if state.settings().record_history {
        let copy = samples.clone();
        state.db.call(move |db| db::insert_samples(db, device_id, &copy)).await?;
    }
    state.hub.publish_with_beats(device_id, &samples, beats);
    Ok(count)
}

// Viewers

enum Viewer {
    Dashboard(TokenHash),
    Widget { widget: Box<Widget>, inline_pictures: bool },
}

impl Viewer {
    fn device_id(&self) -> Option<i64> {
        match self {
            Self::Dashboard(_) => None,
            Self::Widget { widget, .. } => widget.device_id,
        }
    }

    /// Whether a reading from this device belongs on this screen.
    fn watches(&self, device_id: i64, active: bool) -> bool {
        self.device_id().map_or(active, |wanted| wanted == device_id)
    }
}

pub async fn live(
    State(state): State<AppState>,
    Session(session): Session,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    // WebSockets ignore CORS, so without this any website could listen in using our cookie.
    if auth::is_same_origin(&headers) != Some(true) {
        return ApiError::new(StatusCode::FORBIDDEN, auth::CROSS_SITE).into_response();
    }
    limits(upgrade).on_upgrade(move |socket| viewer_session(state, socket, Viewer::Dashboard(session)))
}

pub async fn widget(State(state): State<AppState>, upgrade: WebSocketUpgrade) -> Response {
    limits(upgrade).on_upgrade(async move |mut socket| {
        let viewer = match first_message(&mut socket).await {
            Some(ViewerMessage::Auth { token, inline_pictures }) => {
                let widget = state.db.call(move |db| db::widget_by_token(db, &token)).await.ok().flatten();
                widget.map(|widget| Viewer::Widget { widget: Box::new(widget), inline_pictures })
            }
            _ => None,
        };
        match viewer {
            Some(viewer) => viewer_session(state, socket, viewer).await,
            None => {
                let _ = send(&mut socket, &unauthorized_viewer()).await;
            }
        }
    })
}

fn unauthorized_viewer() -> ViewerEvent {
    ViewerEvent::Error { code: ErrorCode::Unauthorized, message: "This link no longer works.".into() }
}

/// Everything a viewer needs to draw itself from scratch.
async fn snapshot(state: &AppState, viewer: &Viewer) -> Vec<ViewerEvent> {
    let mut events = Vec::new();
    if let Viewer::Widget { widget, inline_pictures } = viewer {
        let mut widget = widget.config.clone().resolve(state.settings().zones.clone());
        if *inline_pictures && let Err(error) = pictures::inline(&state.db, &mut widget.layout).await {
            tracing::warn!("sending a widget without its pictures: {}", error.message);
        }
        events.push(ViewerEvent::Config { widget: Box::new(widget) });
    }
    let now = now_ms();
    let recent = state.hub.recent(viewer.device_id());
    events.push(ViewerEvent::Recent {
        points: recent.iter().map(|s| RecentPoint { age_ms: (now - s.ts).max(0), bpm: s.bpm }).collect(),
    });
    events.push(match state.hub.current(viewer.device_id()) {
        Some((device_id, current)) => ViewerEvent::Hr(reading(state, device_id, current)),
        None => ViewerEvent::Idle,
    });
    events
}

/// Check again that the viewer may still watch, and pick up configuration changes.
async fn refresh(state: &AppState, viewer: Viewer) -> Option<Viewer> {
    match viewer {
        Viewer::Widget { widget, inline_pictures } => state
            .db
            .call(move |db| db::widget_by_token(db, &widget.token))
            .await
            .ok()?
            .map(|widget| Viewer::Widget { widget: Box::new(widget), inline_pictures }),
        Viewer::Dashboard(hash) => state
            .db
            .call(move |db| db.prepare("SELECT 1 FROM sessions WHERE token_hash = ?1")?.exists([hash]))
            .await
            .ok()?
            .then_some(viewer),
    }
}

async fn viewer_session(state: AppState, mut socket: WebSocket, viewer: Viewer) {
    let mut events = state.hub.subscribe();
    // Whatever changed between authentication and subscribing is caught here.
    let Some(mut viewer) = refresh(&state, viewer).await else {
        let _ = send(&mut socket, &unauthorized_viewer()).await;
        return;
    };
    let deck = match &viewer {
        Viewer::Widget { widget, .. } => widget.integration_id,
        Viewer::Dashboard(_) => None,
    };
    let _connected = deck.map(|id| Connected::new(&state, id));
    let mut outbox = snapshot(&state, &viewer).await;
    let mut ping = tokio::time::interval(PING_EVERY);
    let mut last_heard = Instant::now();

    loop {
        for event in outbox.drain(..) {
            if send(&mut socket, &event).await.is_err() {
                return;
            }
        }

        let mut needs_refresh = false;
        tokio::select! {
            message = socket.recv() => match message {
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(message)) => {
                    last_heard = Instant::now();
                    if let (Some(id), Message::Text(text)) = (deck, message)
                        && let Ok(ViewerMessage::Signal { name }) = serde_json::from_str(&text)
                        && is_event_name(&name)
                    {
                        signal(&state, id, &name);
                    }
                }
            },
            _ = ping.tick() => {
                if last_heard.elapsed() > DEAD_AFTER || socket.send(Message::Ping(Default::default())).await.is_err() {
                    return;
                }
                outbox.push(ViewerEvent::Alive);
            }
            event = events.recv() => match event {
                Ok(Event::Sample { device_id, current, active }) if viewer.watches(device_id, active) => {
                    outbox.push(ViewerEvent::Hr(reading(&state, device_id, current)));
                }
                Ok(Event::Idle { device_id, was_active }) if viewer.watches(device_id, was_active) => {
                    outbox.push(ViewerEvent::Idle);
                }
                Ok(Event::DevicesChanged) if matches!(viewer, Viewer::Dashboard(_)) => {
                    outbox.push(ViewerEvent::DevicesChanged);
                }
                Ok(Event::AutomationsChanged) if matches!(viewer, Viewer::Dashboard(_)) => {
                    outbox.push(ViewerEvent::AutomationsChanged);
                }
                Ok(Event::Notice(text)) if matches!(viewer, Viewer::Dashboard(_)) => {
                    outbox.push(ViewerEvent::Notice { text: text.to_string() });
                }
                Ok(Event::IntegrationsChanged | Event::IntegrationsEdited)
                    if matches!(viewer, Viewer::Dashboard(_)) =>
                {
                    outbox.push(ViewerEvent::IntegrationsChanged);
                }
                Ok(Event::OnlineChanged) if matches!(viewer, Viewer::Dashboard(_)) => {
                    outbox.push(ViewerEvent::OnlineChanged);
                }
                Ok(Event::IntegrationsEdited) => needs_refresh = deck.is_some(),
                Ok(Event::Sent { integration_id, name, .. }) if deck == Some(integration_id) => {
                    outbox.push(ViewerEvent::Event { name: name.to_string() });
                }
                Ok(Event::WidgetChanged(id)) => {
                    needs_refresh = matches!(&viewer, Viewer::Widget { widget, .. } if widget.id == id);
                }
                Ok(Event::Triggered { widget_id, name }) => {
                    if matches!(&viewer, Viewer::Widget { widget, .. } if widget.id == widget_id) {
                        outbox.push(ViewerEvent::Event { name: name.to_string() });
                    }
                }
                Ok(Event::SettingsChanged) => {
                    if matches!(viewer, Viewer::Dashboard(_)) {
                        outbox.push(ViewerEvent::SettingsChanged);
                    }
                    needs_refresh = true;
                }
                Err(RecvError::Lagged(_)) => {
                    if matches!(viewer, Viewer::Dashboard(_)) {
                        outbox.extend([
                            ViewerEvent::DevicesChanged,
                            ViewerEvent::AutomationsChanged,
                            ViewerEvent::IntegrationsChanged,
                        ]);
                    }
                    needs_refresh = true;
                }
                Ok(Event::SessionEnded(ended)) => {
                    needs_refresh = matches!(viewer, Viewer::Dashboard(hash) if hash == ended);
                }
                Ok(Event::OtherSessionsEnded(kept)) => {
                    needs_refresh = matches!(viewer, Viewer::Dashboard(hash) if hash != kept);
                }
                Ok(_) => {}
                Err(RecvError::Closed) => return,
            },
        }

        if needs_refresh {
            let Some(refreshed) = refresh(&state, viewer).await else {
                let _ = send(&mut socket, &unauthorized_viewer()).await;
                return;
            };
            viewer = refreshed;
            outbox.extend(snapshot(&state, &viewer).await);
        }
    }
}
