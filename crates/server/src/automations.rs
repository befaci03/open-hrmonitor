//! Automations: when the heart rate does something, do something else. [`crate::rules`] decides when,
//! this does it.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Duration;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use hrm_protocol::Zones;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;

use crate::api::{clean_name, explain_missing_device};
use crate::auth::Session;
use crate::db::{self, Automation};
use crate::error::{ApiError, ApiResult};
use crate::hub::{Current, Event};
use crate::obs::{Obs, Scene};
use crate::rules::{Action, Header, Method, Moment, Order, Rule, Trigger, Watcher, validate_actions};
use crate::{AppState, now_ms};

const MAX_AUTOMATIONS: i64 = 50;
const WEB_TIMEOUT: Duration = Duration::from_secs(10);
/// Runs that may wait while an earlier one is still busy, for example with a slow website.
const MAX_WAITING: usize = 4;
/// Trying something out should not take minutes.
const MAX_WAIT_WHILE_TRYING: u32 = 2000;
/// Stands in when somebody tries an automation without measuring.
const SAMPLE: Current = Current { ts: 0, bpm: 128, min: 87, avg: 114, max: 151, hrv: Some(42), battery: Some(80) };

/// How it went the last time.
#[derive(Clone, Debug, Serialize)]
pub struct LastRun {
    at: i64,
    error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Status {
    active: bool,
    last_run: Option<LastRun>,
}

/// What automations need at hand.
pub struct Outbox {
    web: reqwest::Client,
    status: Mutex<HashMap<i64, Status>>,
}

impl Outbox {
    pub fn new() -> reqwest::Result<Self> {
        let web = reqwest::Client::builder()
            .timeout(WEB_TIMEOUT)
            .redirect(reqwest::redirect::Policy::limited(3))
            .user_agent(concat!("open-hrmonitor/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self { web, status: Mutex::default() })
    }

    fn update(&self, id: i64, change: impl FnOnce(&mut Status)) {
        let mut all = self.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        change(all.entry(id).or_default());
    }
}

// Doing things

/// Replace placeholders such as `{bpm}`. `encode` makes a value safe for where it goes.
pub fn fill_in(text: &str, current: Current, zones: &Zones, encode: impl Fn(&str) -> String) -> String {
    let zone = zones.zone(current.bpm);
    let percent = (u32::from(current.bpm) * 100 + u32::from(zones.max_hr) / 2) / u32::from(zones.max_hr.max(1));
    let values = [
        ("{bpm}", current.bpm.to_string()),
        ("{min}", current.min.to_string()),
        ("{avg}", current.avg.to_string()),
        ("{max}", current.max.to_string()),
        ("{percent}", percent.to_string()),
        ("{zone}", zone.to_string()),
        ("{zone_name}", zones.name(zone).to_owned()),
        // Zero when unknown, so that JSON around it stays valid.
        ("{hrv}", current.hrv.unwrap_or_default().to_string()),
        ("{battery}", current.battery.unwrap_or_default().to_string()),
    ];
    values.iter().fold(text.to_owned(), |text, (name, value)| text.replace(name, &encode(value)))
}

fn url_encoded(value: &str) -> String {
    let keep = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte);
    value.bytes().map(|byte| if keep(byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
}

/// A value for inside the quotes of a JSON string.
fn json_escaped(value: &str) -> String {
    let quoted = Value::from(value).to_string();
    quoted[1..quoted.len() - 1].to_owned()
}

async fn open(
    client: &reqwest::Client,
    method: Method,
    url: String,
    headers: Vec<Header>,
    body: String,
) -> Result<(), String> {
    let url = reqwest::Url::parse(&url).map_err(|_| "This link is not a valid address.")?;
    let host = url.host_str().unwrap_or_default().to_owned();
    let mut request = match method {
        Method::Get => client.get(url),
        Method::Post => client.post(url),
        Method::Put => client.put(url),
        Method::Patch => client.patch(url),
        Method::Delete => client.delete(url),
    };
    if method != Method::Get && !body.is_empty() {
        if !headers.iter().any(|header| header.name.eq_ignore_ascii_case("content-type")) {
            let is_json = serde_json::from_str::<Value>(&body).is_ok_and(|value| value.is_object() || value.is_array());
            let kind = if is_json { "application/json" } else { "text/plain; charset=utf-8" };
            request = request.header("Content-Type", kind);
        }
        request = request.body(body);
    }
    for Header { name, value } in headers {
        request = request.header(name, value);
    }
    // Links often contain a secret, so errors only ever name the host.
    match request.send().await {
        Ok(response) if response.status().is_success() => Ok(()),
        Ok(response) => Err(format!("{host} answered with an error ({}).", response.status().as_u16())),
        Err(error) if error.is_timeout() => Err(format!("{host} took too long to answer.")),
        Err(_) => Err(format!("{host} cannot be reached.")),
    }
}

async fn perform(state: &AppState, action: &Action, current: Current) -> Result<(), String> {
    let internal = |error: ApiError| error.message;
    let settings = state.settings();
    let plain = |text: &str| fill_in(text, current, &settings.zones, str::to_owned);
    match action {
        Action::Web { method, url, headers, body } => {
            let url = fill_in(url, current, &settings.zones, url_encoded);
            let body = if body.trim_start().starts_with(['{', '[']) {
                fill_in(body, current, &settings.zones, json_escaped)
            } else {
                fill_in(body, current, &settings.zones, str::to_owned)
            };
            let filled = |header: &Header| Header {
                name: header.name.clone(),
                value: fill_in(&header.value, current, &settings.zones, str::to_owned),
            };
            open(&state.outbox.web, *method, url, headers.iter().map(filled).collect(), body).await
        }
        Action::Discord { url, text, name, card } => {
            let mut message = if *card {
                let color = settings.zones.color(settings.zones.zone(current.bpm));
                let color = u32::from_str_radix(color.trim_start_matches('#'), 16).unwrap_or_default();
                json!({ "embeds": [{ "description": plain(text), "color": color }] })
            } else {
                json!({ "content": plain(text) })
            };
            if !name.trim().is_empty() {
                message["username"] = plain(name).into();
            }
            open(&state.outbox.web, Method::Post, url.clone(), Vec::new(), message.to_string()).await
        }
        Action::Notice { text } => {
            state.hub.send(Event::Notice(plain(text).into()));
            Ok(())
        }
        Action::Wait { ms } => {
            tokio::time::sleep(Duration::from_millis((*ms).into())).await;
            Ok(())
        }
        Action::Automation { automation_id, enabled } => {
            let (id, enabled) = (*automation_id, *enabled);
            match state.db.call(move |db| db::switch_automation(db, id, enabled)).await.map_err(internal)? {
                0 => Err("The automation to switch was deleted.".into()),
                _ => {
                    state.hub.send(Event::AutomationsEdited);
                    Ok(())
                }
            }
        }
        Action::Integration { integration_id, name, text } => {
            let integration_id = *integration_id;
            let all = state.db.call(|db| db::integrations(db)).await.map_err(internal)?;
            match all.iter().find(|one| one.id == integration_id) {
                None => return Err("The integration was deleted.".into()),
                Some(one) if !one.enabled => return Err(format!("{} is switched off.", one.name)),
                Some(one) if !state.links.is_connected(one.id) => {
                    return Err(format!("{} is not connected.", one.name));
                }
                Some(_) => {}
            }
            state.hub.send(Event::Sent { integration_id, name: name.as_str().into(), text: plain(text).into() });
            Ok(())
        }
        Action::Widget { widget_id, event } => {
            let widget_id = *widget_id;
            let widget = state.db.call(move |db| db::widget_by_id(db, widget_id)).await.map_err(internal)?;
            if widget.is_none() {
                return Err("The widget was deleted.".into());
            }
            state.hub.send(Event::Triggered { widget_id, name: event.as_str().into() });
            Ok(())
        }
        Action::ObsScene { scene } => connect_to_obs(state).await?.switch_to(scene).await,
        Action::ObsSource { scene, source, show } => connect_to_obs(state).await?.show(scene, source, *show).await,
        Action::ObsControl { command } => connect_to_obs(state).await?.control(*command).await,
        Action::ObsText { source, text } => connect_to_obs(state).await?.set_text(source, &plain(text)).await,
        Action::ObsFilter { source, filter, enabled } => {
            connect_to_obs(state).await?.set_filter(source, filter, *enabled).await
        }
        Action::ObsMute { source, mute } => connect_to_obs(state).await?.set_mute(source, *mute).await,
    }
}

async fn connect_to_obs(state: &AppState) -> Result<crate::obs::Connection, String> {
    let obs = state.db.call(|db| db::obs(db)).await.map_err(|error| error.message)?;
    obs.connect().await
}

/// Do everything on the list, also when something in between fails. One result per action.
async fn perform_all(state: &AppState, actions: &[Action], current: Current) -> Vec<Option<String>> {
    let mut errors = Vec::with_capacity(actions.len());
    for action in actions {
        errors.push(perform(state, action, current).await.err());
    }
    errors
}

// Watching

struct Run {
    actions: Vec<Action>,
    current: Current,
}

/// An automation that is switched on.
struct Running {
    automation: Automation,
    watcher: Watcher,
    /// Chance decided against this run, so there is nothing to put back afterwards either.
    sat_out: bool,
    turn: usize,
    /// Leads to a task that works through the runs in order, so that the lights never go back to normal
    /// before they turned red. It finishes what is left and ends when this is dropped.
    queue: mpsc::Sender<Run>,
}

impl Running {
    fn new(state: &AppState, automation: Automation, watcher: Watcher) -> Self {
        let (queue, mut runs) = mpsc::channel::<Run>(MAX_WAITING);
        let (state, id) = (state.clone(), automation.id);
        tokio::spawn(async move {
            while let Some(run) = runs.recv().await {
                let error = perform_all(&state, &run.actions, run.current).await.into_iter().flatten().next();
                if let Some(error) = &error {
                    tracing::warn!("automation {id}: {error}");
                }
                state.outbox.update(id, |status| status.last_run = Some(LastRun { at: now_ms(), error }));
                state.hub.send(Event::AutomationsChanged);
            }
        });
        Self { automation, watcher, sat_out: false, turn: 0, queue }
    }

    fn react(&mut self, state: &AppState, moment: Option<Moment>) {
        let Some(moment) = moment else { return };
        let (id, active) = (self.automation.id, self.watcher.is_active());
        state.outbox.update(id, |status| status.active = active);
        state.hub.send(Event::AutomationsChanged);

        let rule = &self.automation.rule;
        let actions = match moment {
            Moment::Then => {
                self.sat_out = random_below(100) >= usize::from(rule.chance);
                let one = |index: usize| rule.then.get(index).cloned().into_iter().collect();
                let count = rule.then.len().max(1);
                match rule.order {
                    _ if self.sat_out => Vec::new(),
                    Order::All => rule.then.clone(),
                    Order::Random => one(random_below(count)),
                    Order::Turns => {
                        self.turn += 1;
                        one((self.turn - 1) % count)
                    }
                }
            }
            Moment::Afterwards if std::mem::take(&mut self.sat_out) => Vec::new(),
            Moment::Afterwards => rule.afterwards.clone(),
        };
        if actions.is_empty() {
            return;
        }
        // A signal can come before this one has seen a reading of its own.
        let known = || state.hub.current(self.automation.device_id).map(|(_, current)| current);
        let run = Run { actions, current: self.watcher.latest().or_else(known).unwrap_or_default() };
        if self.queue.try_send(run).is_err() {
            tracing::warn!("automation {id}: skipped, because earlier runs are still busy");
        }
    }

    /// The devices that this one follows, whether they measure or not.
    fn follows_one_of(&self, devices: &HashSet<i64>) -> bool {
        self.automation.device_id.map_or(!devices.is_empty(), |wanted| devices.contains(&wanted))
    }

    /// Switched off, changed or deleted. If something is going on, put things back in order.
    fn stop(mut self, state: &AppState) {
        let moment = self.watcher.end();
        self.react(state, moment);
    }
}

/// Good enough to throw a die.
fn random_below(limit: usize) -> usize {
    let mut bytes = [0; 4];
    getrandom::fill(&mut bytes).map_or(0, |()| u32::from_le_bytes(bytes) as usize % limit)
}

async fn reload(state: &AppState, running: &mut HashMap<i64, Running>) {
    let Ok(automations) = state.db.call(|db| db::automations(db)).await else { return };
    let online = state.hub.online();
    let mut old = std::mem::take(running);
    for automation in automations.into_iter().filter(|automation| automation.enabled) {
        let id = automation.id;
        let kept = old.remove(&id);
        let next = match kept {
            Some(mut same)
                if same.automation.rule.waits_like(&automation.rule)
                    && same.automation.device_id == automation.device_id =>
            {
                same.automation = automation;
                same
            }
            changed => {
                if let Some(changed) = changed {
                    changed.stop(state);
                }
                let already = state.hub.current(automation.device_id);
                let connected = automation.device_id.map_or(!online.is_empty(), |wanted| online.contains(&wanted));
                let watcher = Watcher::joining(&automation.rule, now_ms(), already, connected);
                state.outbox.update(id, |status| status.active = watcher.is_active());
                Running::new(state, automation, watcher)
            }
        };
        running.insert(id, next);
    }
    for (_, gone) in old {
        gone.stop(state);
    }
}

/// Follow every reading for as long as the server runs.
pub async fn run_automations(state: AppState) {
    let mut events = state.hub.subscribe();
    let mut running = HashMap::new();
    reload(&state, &mut running).await;
    let mut online = state.hub.online();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            event = events.recv() => match event {
                Ok(Event::Sample { device_id, current, active }) => {
                    let zones = &state.settings().zones;
                    for one in running.values_mut() {
                        if one.automation.device_id.map_or(active, |wanted| wanted == device_id) {
                            let moment =
                                one.watcher.reading(&one.automation.rule, zones, now_ms(), device_id, current);
                            one.react(&state, moment);
                        }
                    }
                }
                Ok(Event::Idle { device_id, was_active }) => {
                    for one in running.values_mut() {
                        if one.automation.device_id.map_or(was_active, |wanted| wanted == device_id) {
                            let moment = one.watcher.idle(&one.automation.rule, now_ms());
                            one.react(&state, moment);
                        }
                    }
                }
                Ok(Event::DevicesChanged) => {
                    let before = std::mem::replace(&mut online, state.hub.online());
                    for one in running.values_mut() {
                        let rule = &one.automation.rule;
                        let moment = match (one.follows_one_of(&before), one.follows_one_of(&online)) {
                            (false, true) if rule.trigger == Trigger::Connected => one.watcher.happened(rule, now_ms()),
                            (true, false) if rule.trigger == Trigger::Connected => one.watcher.end(),
                            (true, false) if rule.trigger == Trigger::Disconnected => {
                                one.watcher.happened(rule, now_ms())
                            }
                            _ => None,
                        };
                        one.react(&state, moment);
                    }
                }
                Ok(Event::Signalled { integration_id, name }) => {
                    for one in running.values_mut() {
                        let rule = &one.automation.rule;
                        let is_meant = matches!(&rule.trigger, Trigger::Signal { integration_id: wanted, name: signal }
                            if *wanted == integration_id && **signal == *name);
                        if is_meant {
                            let moment = one.watcher.happened(rule, now_ms());
                            one.react(&state, moment);
                        }
                    }
                }
                // Removing a device changes the automations that were tied to it.
                Ok(Event::AutomationsEdited | Event::SettingsChanged) | Err(RecvError::Lagged(_)) => {
                    reload(&state, &mut running).await;
                    state.hub.send(Event::AutomationsChanged);
                }
                Ok(_) => {}
                Err(RecvError::Closed) => return,
            },
            _ = tick.tick() => {
                let zones = &state.settings().zones;
                for one in running.values_mut() {
                    let moment = one.watcher.tick(&one.automation.rule, zones, now_ms());
                    one.react(&state, moment);
                }
            }
        }
    }
}

// API

#[derive(Serialize)]
pub struct AutomationView {
    #[serde(flatten)]
    automation: Automation,
    #[serde(flatten)]
    status: Status,
}

pub async fn list(State(state): State<AppState>, _: Session) -> ApiResult<Json<Vec<AutomationView>>> {
    let automations = state.db.call(|db| db::automations(db)).await?;
    let all = state.outbox.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let view = |automation: Automation| AutomationView {
        status: all.get(&automation.id).filter(|_| automation.enabled).cloned().unwrap_or_default(),
        automation,
    };
    Ok(Json(automations.into_iter().map(view).collect()))
}

#[derive(Deserialize)]
pub struct AutomationRequest {
    name: String,
    enabled: bool,
    device_id: Option<i64>,
    rule: Rule,
}

impl AutomationRequest {
    fn check(self) -> ApiResult<(String, bool, Option<i64>, String)> {
        self.rule.validate().map_err(ApiError::bad_request)?;
        let rule = serde_json::to_string(&self.rule).map_err(ApiError::internal)?;
        Ok((clean_name(&self.name)?, self.enabled, self.device_id, rule))
    }
}

pub async fn create(
    State(state): State<AppState>,
    _: Session,
    Json(body): Json<AutomationRequest>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let (name, enabled, device_id, rule) = body.check()?;
    let id = state
        .db
        .call(move |db| {
            if db.query_row("SELECT count(*) FROM automations", [], |row| row.get::<_, i64>(0))? >= MAX_AUTOMATIONS {
                return Ok(Err(ApiError::bad_request("There can be at most 50 automations.")));
            }
            let inserted = explain_missing_device(db.execute(
                "INSERT INTO automations (name, enabled, device_id, rule) VALUES (?1, ?2, ?3, ?4)",
                params![name, enabled, device_id, rule],
            ))?;
            Ok(inserted.map(|_| db.last_insert_rowid()).ok_or_else(|| ApiError::not_found("device")))
        })
        .await??;
    state.hub.send(Event::AutomationsEdited);
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

pub async fn update(
    State(state): State<AppState>,
    _: Session,
    Path(id): Path<i64>,
    Json(body): Json<AutomationRequest>,
) -> ApiResult<StatusCode> {
    let (name, enabled, device_id, rule) = body.check()?;
    let updated = state
        .db
        .call(move |db| {
            explain_missing_device(db.execute(
                "UPDATE automations SET name = ?1, enabled = ?2, device_id = ?3, rule = ?4 WHERE id = ?5",
                params![name, enabled, device_id, rule, id],
            ))
        })
        .await?;
    match updated {
        None => Err(ApiError::not_found("device")),
        Some(0) => Err(ApiError::not_found("automation")),
        Some(_) => {
            state.hub.send(Event::AutomationsEdited);
            Ok(StatusCode::NO_CONTENT)
        }
    }
}

pub async fn delete(State(state): State<AppState>, _: Session, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    if state.db.call(move |db| db.execute("DELETE FROM automations WHERE id = ?1", [id])).await? == 0 {
        return Err(ApiError::not_found("automation"));
    }
    state.hub.send(Event::AutomationsEdited);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct TryRequest {
    actions: Vec<Action>,
}

/// Do these things right now, and tell how each of them went.
pub async fn try_out(
    State(state): State<AppState>,
    _: Session,
    Json(body): Json<TryRequest>,
) -> ApiResult<Json<Vec<Option<String>>>> {
    validate_actions(&body.actions).map_err(ApiError::bad_request)?;
    let mut actions = body.actions;
    for action in &mut actions {
        if let Action::Wait { ms } = action {
            *ms = (*ms).min(MAX_WAIT_WHILE_TRYING);
        }
    }
    let current = state.hub.current(None).map_or(SAMPLE, |(_, current)| current);
    Ok(Json(perform_all(&state, &actions, current).await))
}

pub async fn get_obs(State(state): State<AppState>, _: Session) -> ApiResult<Json<Value>> {
    let obs = state.db.call(|db| db::obs(db)).await?;
    Ok(Json(json!({ "address": obs.address, "has_password": !obs.password.is_empty() })))
}

#[derive(Deserialize)]
pub struct ObsRequest {
    address: String,
    /// Left out to keep the current one, since the dashboard never gets to see it.
    password: Option<String>,
}

pub async fn put_obs(State(state): State<AppState>, _: Session, Json(body): Json<ObsRequest>) -> ApiResult<StatusCode> {
    let address = body.address.trim().to_owned();
    if !Obs::is_address(&address) || address.len() > 255 {
        return Err(ApiError::bad_request("The address of OBS looks like localhost:4455."));
    }
    if body.password.as_ref().is_some_and(|password| password.len() > 1000) {
        return Err(ApiError::bad_request("This password is too long."));
    }
    state.db.call(move |db| db::save_obs(db, &address, body.password.as_deref())).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Doubles as a test of the connection.
pub async fn obs_scenes(State(state): State<AppState>, _: Session) -> ApiResult<Json<Vec<Scene>>> {
    let scenes = async { connect_to_obs(&state).await?.scenes().await };
    scenes.await.map(Json).map_err(|error| ApiError::new(StatusCode::BAD_GATEWAY, error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_cannot_break_out_of_links_or_json() {
        let mut zones = Zones::default();
        zones.names[1] = "a\"b&c d".into();
        let link = fill_in("http://x/?z={zone_name}&b={bpm}&p={percent}", SAMPLE, &zones, url_encoded);
        assert_eq!(link, "http://x/?z=a%22b%26c%20d&b=128&p=67");
        let body = fill_in(r#"{"bpm": {bpm}, "text": "{zone_name}", "other": "{x}"}"#, SAMPLE, &zones, json_escaped);
        let body: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body, json!({ "bpm": 128, "text": "a\"b&c d", "other": "{x}" }));
    }
}
