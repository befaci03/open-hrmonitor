//! Widgets from the internet. Nothing in here happens until the owner asks for it.
//!
//! A gallery is a web address with a `gallery.json` that lists its widgets, and `widgets/{id}.json` with
//! each of them. That can be our own server for galleries or any place that hosts files. A list in our
//! repository says which galleries are known to be good or bad, unless the owner prefers another one.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use reqwest::Url;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;

use crate::auth::Session;
use crate::error::{ApiError, ApiResult};
use crate::hub::Event;
use crate::network::is_nearby;
use crate::{AppState, now_ms};

/// Which galleries can be trusted, as of this version.
const KNOWN_SOURCES: &str = include_str!("../../../service/sources.jsonl");
pub const KNOWN_SOURCES_URL: &str =
    "https://raw.githubusercontent.com/befaci03/open-hrmonitor/develop/service/sources.jsonl";
pub const FORMAT: &str = "open-hrmonitor-gallery";

const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_LIST: usize = 256 * 1024;
const MAX_CATALOG: usize = 2 * 1024 * 1024;
const MAX_WIDGET: usize = 20 * 1024 * 1024;
const MAX_SOURCES: i64 = 20;
const MAX_WIDGETS: usize = 2000;

pub struct Online {
    web: reqwest::Client,
    /// One sync at a time.
    busy: tokio::sync::Mutex<()>,
}

impl Online {
    pub fn new() -> reqwest::Result<Self> {
        // A gallery may move things around on its own server, but not send us somewhere else.
        let stay = reqwest::redirect::Policy::custom(|attempt| {
            let first = attempt.previous().first();
            let same = first.is_some_and(|from| from.origin() == attempt.url().origin());
            if same && attempt.previous().len() <= 3 { attempt.follow() } else { attempt.stop() }
        });
        let web = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .redirect(stay)
            .user_agent(concat!("open-hrmonitor/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self { web, busy: tokio::sync::Mutex::default() })
    }

    /// Download something, but not more than expected. Errors are for the owner to read.
    async fn fetch(&self, url: &str, limit: usize) -> Result<Vec<u8>, String> {
        let response = self.web.get(url).send().await.map_err(|error| explain(&error))?;
        match response.status() {
            StatusCode::OK => read(response, limit).await,
            StatusCode::NOT_FOUND => Err("There is nothing at this address.".into()),
            status => Err(format!("It answered with an error ({}).", status.as_u16())),
        }
    }
}

async fn read(mut response: reqwest::Response, limit: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| explain(&error))? {
        if bytes.len() + chunk.len() > limit {
            return Err("It sent far too much.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn explain(error: &reqwest::Error) -> String {
    if error.is_timeout() { "It does not answer.".into() } else { "It cannot be reached.".into() }
}

// Trust

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustLevel {
    High,
    Medium,
    Low,
    /// Never load anything from there.
    None,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Known {
    url: String,
    trust_level: TrustLevel,
    /// How sure we are, up to 99. Nothing is ever certain.
    confidence: u8,
    /// What the gallery is up to, in a sentence.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    reason: String,
}

/// The good ones are on the first line, the bad ones on the second. Comments at the end of a line are fine.
fn parse_known(text: &str) -> Option<Vec<Known>> {
    let mut all = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with("//")) {
        let end = line.rfind(']')?;
        all.extend(serde_json::from_str::<Vec<Known>>(&line[..=end]).ok()?);
    }
    Some(all)
}

/// What is known about an address. An entry counts for everything below it, and the worst one wins.
fn trust_in(known: &[Known], url: &str) -> Option<Known> {
    let covers = |one: &&Known| {
        let base = one.url.trim_end_matches('/');
        !base.is_empty() && url.strip_prefix(base).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    known.iter().filter(covers).max_by_key(|one| one.trust_level).cloned()
}

fn known_sources(db: &Connection) -> rusqlite::Result<Vec<Known>> {
    let newest: Option<String> =
        db.query_row("SELECT known FROM online WHERE id = 1", [], |row| row.get(0)).optional()?.flatten();
    Ok(newest.and_then(|text| parse_known(&text)).or_else(|| parse_known(KNOWN_SOURCES)).unwrap_or_default())
}

/// Address of the list that the owner chose instead of ours.
fn other_list(db: &Connection) -> rusqlite::Result<Option<String>> {
    db.query_row("SELECT url FROM other_list WHERE id = 1", [], |row| row.get(0)).optional()
}

// Galleries

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    id: String,
    name: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    tags: Vec<String>,
    /// Whether it runs code of its own, as far as the gallery says.
    #[serde(default)]
    code: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Catalog {
    format: String,
    name: String,
    #[serde(default)]
    description: String,
    /// Whether people can send in widgets.
    #[serde(default)]
    submissions: bool,
    /// Whether they need an account for that.
    #[serde(default)]
    accounts: bool,
    widgets: Vec<Entry>,
}

fn is_widget_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn shorten(text: &mut String, limit: usize) {
    *text = text.chars().filter(|c| !c.is_control()).take(limit).collect();
}

impl Catalog {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        const NO_GALLERY: &str = "This is not a gallery of widgets.";
        let mut catalog: Self = serde_json::from_slice(bytes).map_err(|_| NO_GALLERY)?;
        if catalog.format != FORMAT {
            return Err(NO_GALLERY.into());
        }
        shorten(&mut catalog.name, 60);
        shorten(&mut catalog.description, 300);
        catalog.widgets.retain(|one| is_widget_id(&one.id) && !one.name.trim().is_empty());
        catalog.widgets.truncate(MAX_WIDGETS);
        for one in &mut catalog.widgets {
            shorten(&mut one.name, 64);
            shorten(&mut one.author, 40);
            shorten(&mut one.description, 300);
            one.tags.truncate(6);
            one.tags.iter_mut().for_each(|tag| shorten(tag, 24));
        }
        Ok(catalog)
    }
}

/// A gallery that the owner added.
struct Source {
    id: i64,
    url: String,
    catalog: Option<Catalog>,
    synced_at: Option<i64>,
    error: Option<String>,
}

impl Source {
    fn from_row(row: &Row) -> rusqlite::Result<Self> {
        let catalog: Option<String> = row.get(2)?;
        Ok(Self {
            id: row.get(0)?,
            url: row.get(1)?,
            catalog: catalog.and_then(|text| serde_json::from_str(&text).ok()),
            synced_at: row.get(3)?,
            error: row.get(4)?,
        })
    }
}

fn sources(db: &Connection) -> rusqlite::Result<Vec<Source>> {
    let mut statement = db.prepare_cached("SELECT id, url, catalog, synced_at, error FROM galleries ORDER BY id")?;
    statement.query_map([], Source::from_row)?.collect()
}

/// Only addresses that nobody on the way can tamper with, or that are at home.
fn safe_url(text: &str) -> Result<Url, &'static str> {
    const BAD: &str = "Enter a web address that starts with https://.";
    let mut url = Url::parse(text.trim()).map_err(|_| BAD)?;
    let host = url.host_str().ok_or(BAD)?.trim_matches(['[', ']']).to_owned();
    let is_home = host == "localhost" || host.ends_with(".local") || host.parse::<IpAddr>().is_ok_and(is_nearby);
    match url.scheme() {
        "https" => {}
        "http" if is_home => {}
        _ => return Err(BAD),
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("The address must not contain a password.");
    }
    url.set_fragment(None);
    Ok(url)
}

/// Bring the address of a gallery into the one form that we store and compare.
fn clean_url(text: &str) -> Result<String, &'static str> {
    let mut url = safe_url(text)?;
    url.set_query(None);
    let url = url.to_string();
    let url = url.trim_end_matches('/');
    Ok(url.strip_suffix("/gallery.json").unwrap_or(url).trim_end_matches('/').to_owned())
}

async fn fetch_list(state: &AppState, url: &str) -> Result<String, String> {
    let text = String::from_utf8(state.online.fetch(url, MAX_LIST).await?).unwrap_or_default();
    // An empty answer is a mistake, a list without entries is not.
    let is_list = !text.trim().is_empty() && parse_known(&text).is_some();
    if is_list { Ok(text) } else { Err("This is not a list of known galleries.".into()) }
}

fn save_list(db: &Connection, list: Result<String, String>) -> rusqlite::Result<usize> {
    match list {
        Ok(text) => db.execute(
            "INSERT INTO online (id, known, synced_at, error) VALUES (1, ?1, ?2, NULL)
             ON CONFLICT (id) DO UPDATE SET known = ?1, synced_at = ?2, error = NULL",
            params![text, now_ms()],
        ),
        Err(error) => db.execute(
            "INSERT INTO online (id, error) VALUES (1, ?1) ON CONFLICT (id) DO UPDATE SET error = ?1",
            [error],
        ),
    }
}

/// Get the latest list of known sources and the catalog of every gallery.
async fn sync(state: &AppState) -> ApiResult<()> {
    let _alone = state.online.busy.lock().await;
    let other = state.db.call(|db| other_list(db)).await?;
    let list = fetch_list(state, other.as_deref().unwrap_or(&state.options.sources_url)).await;
    state.db.call(move |db| save_list(db, list)).await?;
    for source in state.db.call(|db| sources(db)).await? {
        sync_one(state, source.id, &source.url).await?;
    }
    state.hub.send(Event::OnlineChanged);
    Ok(())
}

async fn sync_one(state: &AppState, id: i64, url: &str) -> ApiResult<()> {
    let bytes = state.online.fetch(&format!("{url}/gallery.json"), MAX_CATALOG).await;
    let catalog = bytes.and_then(|bytes| Catalog::parse(&bytes));
    state
        .db
        .call(move |db| match catalog.map(|catalog| serde_json::to_string(&catalog).unwrap_or_default()) {
            Ok(catalog) => db.execute(
                "UPDATE galleries SET catalog = ?1, synced_at = ?2, error = NULL WHERE id = ?3",
                params![catalog, now_ms(), id],
            ),
            // The old catalog stays, most of it will still be there.
            Err(error) => db.execute("UPDATE galleries SET error = ?1 WHERE id = ?2", params![error, id]),
        })
        .await?;
    Ok(())
}

/// Sync now and then, if the owner wants that.
pub async fn run_online(state: AppState) {
    let mut events = state.hub.subscribe();
    let mut tried_at = 0;
    loop {
        let hours = i64::from(state.settings().sync_hours);
        if hours > 0 {
            let last = state
                .db
                .call(|db| db.query_row("SELECT max(synced_at) FROM online", [], |row| row.get::<_, Option<i64>>(0)))
                .await
                .ok()
                .flatten()
                .unwrap_or(0);
            let now = now_ms();
            // After a failure, an hour is soon enough.
            if now - last >= hours * 3_600_000 && now - tried_at >= 3_600_000 {
                tried_at = now;
                if let Err(error) = sync(&state).await {
                    tracing::warn!("syncing the galleries failed: {}", error.message);
                }
            }
        }
        let pause = tokio::time::sleep(Duration::from_secs(600));
        tokio::pin!(pause);
        loop {
            tokio::select! {
                () = &mut pause => break,
                event = events.recv() => match event {
                    Ok(Event::SettingsChanged) => break,
                    Err(RecvError::Closed) => return,
                    _ => {}
                },
            }
        }
    }
}

// API

#[derive(Serialize)]
struct SourceView {
    id: i64,
    url: String,
    name: Option<String>,
    description: Option<String>,
    submissions: bool,
    accounts: bool,
    /// Name of the owner there, once they signed in.
    account: Option<String>,
    widgets: usize,
    trust: Option<Known>,
    synced_at: Option<i64>,
    error: Option<String>,
}

#[derive(Serialize)]
pub struct Overview {
    /// The list of known sources itself.
    known: usize,
    known_synced_at: Option<i64>,
    known_error: Option<String>,
    /// Where it comes from, if it is not ours.
    other_list: Option<String>,
    sources: Vec<SourceView>,
    /// Galleries that are known to be good and not added yet.
    suggestions: Vec<Known>,
}

fn overview(db: &Connection) -> rusqlite::Result<Overview> {
    let known = known_sources(db)?;
    let read = |row: &Row| Ok((row.get(0)?, row.get(1)?));
    let (known_synced_at, known_error) =
        db.query_row("SELECT synced_at, error FROM online WHERE id = 1", [], read).optional()?.unwrap_or_default();
    let mut accounts: HashMap<i64, String> = db
        .prepare_cached("SELECT gallery_id, name FROM gallery_accounts")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut view = |source: Source| SourceView {
        id: source.id,
        account: accounts.remove(&source.id),
        accounts: source.catalog.as_ref().is_some_and(|catalog| catalog.accounts),
        trust: trust_in(&known, &source.url),
        name: source.catalog.as_ref().map(|catalog| catalog.name.clone()),
        description: source.catalog.as_ref().map(|catalog| catalog.description.clone()),
        submissions: source.catalog.as_ref().is_some_and(|catalog| catalog.submissions),
        widgets: source.catalog.as_ref().map_or(0, |catalog| catalog.widgets.len()),
        url: source.url,
        synced_at: source.synced_at,
        error: source.error,
    };
    let sources: Vec<_> = sources(db)?.into_iter().map(&mut view).collect();
    let is_new = |one: &&Known| {
        one.trust_level <= TrustLevel::Medium
            && !sources.iter().any(|source| source.url == one.url.trim_end_matches('/'))
    };
    let suggestions = known.iter().filter(is_new).cloned().collect();
    let other_list = other_list(db)?;
    Ok(Overview { known: known.len(), known_synced_at, known_error, other_list, sources, suggestions })
}

pub async fn show(State(state): State<AppState>, _: Session) -> ApiResult<Json<Overview>> {
    Ok(Json(state.db.call(|db| overview(db)).await?))
}

pub async fn sync_now(State(state): State<AppState>, _: Session) -> ApiResult<Json<Overview>> {
    sync(&state).await?;
    Ok(Json(state.db.call(|db| overview(db)).await?))
}

#[derive(Deserialize)]
pub struct ListRequest {
    /// Nothing goes back to ours.
    url: Option<String>,
}

/// Believe somebody else about which galleries are good. The dashboard warns the owner before.
pub async fn change_list(
    State(state): State<AppState>,
    _: Session,
    Json(body): Json<ListRequest>,
) -> ApiResult<Json<Overview>> {
    let url = body.url.map(|url| safe_url(&url)).transpose().map_err(ApiError::bad_request)?.map(String::from);
    let url = url.filter(|url| *url != state.options.sources_url);
    let _alone = state.online.busy.lock().await;
    let list = fetch_list(&state, url.as_deref().unwrap_or(&state.options.sources_url)).await;
    if url.is_some()
        && let Err(error) = list
    {
        return Err(ApiError::bad_request(error));
    }
    let change = move |db: &mut Connection| {
        let change = db.transaction()?;
        // Nothing from the previous list may stay. Ours also came with this version, so it works offline.
        change.execute_batch("DELETE FROM other_list; DELETE FROM online;")?;
        if let Some(url) = url {
            change.execute("INSERT INTO other_list (id, url) VALUES (1, ?1)", [url])?;
        }
        save_list(&change, list)?;
        change.commit()?;
        overview(db)
    };
    let changed = state.db.call(change).await?;
    state.hub.send(Event::OnlineChanged);
    Ok(Json(changed))
}

#[derive(Deserialize)]
pub struct SourceRequest {
    url: String,
}

#[derive(Serialize)]
pub struct Checked {
    url: String,
    trust: Option<Known>,
    /// Set when that is not our opinion, but the one of this list.
    other_list: Option<String>,
}

/// What we know about a gallery, before anything is loaded from it.
pub async fn check_source(
    State(state): State<AppState>,
    _: Session,
    Json(body): Json<SourceRequest>,
) -> ApiResult<Json<Checked>> {
    let url = clean_url(&body.url).map_err(ApiError::bad_request)?;
    let (known, other_list) = state.db.call(|db| Ok((known_sources(db)?, other_list(db)?))).await?;
    Ok(Json(Checked { trust: trust_in(&known, &url), url, other_list }))
}

pub async fn add_source(
    State(state): State<AppState>,
    _: Session,
    Json(body): Json<SourceRequest>,
) -> ApiResult<(StatusCode, Json<Overview>)> {
    let url = clean_url(&body.url).map_err(ApiError::bad_request)?;
    let known = state.db.call(|db| known_sources(db)).await?;
    if trust_in(&known, &url).is_some_and(|one| one.trust_level == TrustLevel::None) {
        return Err(ApiError::bad_request("This gallery cannot be trusted at all, so it is blocked."));
    }
    let bytes = state.online.fetch(&format!("{url}/gallery.json"), MAX_CATALOG).await;
    let catalog = bytes.and_then(|bytes| Catalog::parse(&bytes)).map_err(ApiError::bad_request)?;
    let catalog = serde_json::to_string(&catalog).map_err(ApiError::internal)?;
    let added = state
        .db
        .call(move |db| {
            if db.query_row("SELECT count(*) FROM galleries", [], |row| row.get::<_, i64>(0))? >= MAX_SOURCES {
                return Ok(None);
            }
            let add = "INSERT INTO galleries (url, catalog, synced_at) VALUES (?1, ?2, ?3)
                       ON CONFLICT (url) DO UPDATE SET catalog = ?2, synced_at = ?3, error = NULL";
            db.execute(add, params![url, catalog, now_ms()])?;
            overview(db).map(Some)
        })
        .await?;
    let added = added.ok_or_else(|| ApiError::bad_request("There can be at most 20 galleries."))?;
    state.hub.send(Event::OnlineChanged);
    Ok((StatusCode::CREATED, Json(added)))
}

pub async fn remove_source(State(state): State<AppState>, _: Session, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    leave(&state, id).await?;
    match state.db.call(move |db| db.execute("DELETE FROM galleries WHERE id = ?1", [id])).await? {
        0 => Err(ApiError::not_found("gallery")),
        _ => {
            state.hub.send(Event::OnlineChanged);
            Ok(StatusCode::NO_CONTENT)
        }
    }
}

#[derive(Serialize)]
pub struct Offer {
    source_id: i64,
    source: String,
    trust: Option<Known>,
    #[serde(flatten)]
    entry: Entry,
}

/// The widgets of all galleries. Those without any trust are left out, even if somebody added them.
pub async fn widgets(State(state): State<AppState>, _: Session) -> ApiResult<Json<Vec<Offer>>> {
    let find = |db: &mut Connection| {
        let known = known_sources(db)?;
        let mut offers = Vec::new();
        for source in sources(db)? {
            let trust = trust_in(&known, &source.url);
            let is_banned = trust.as_ref().is_some_and(|trust| trust.trust_level == TrustLevel::None);
            let Some(catalog) = source.catalog.filter(|_| !is_banned) else { continue };
            offers.extend(catalog.widgets.into_iter().map(|entry| Offer {
                source_id: source.id,
                source: catalog.name.clone(),
                trust: trust.clone(),
                entry,
            }));
        }
        Ok(offers)
    };
    Ok(Json(state.db.call(find).await?))
}

async fn source_url(state: &AppState, id: i64) -> ApiResult<Arc<str>> {
    let find = move |db: &mut Connection| {
        let url: Option<String> =
            db.query_row("SELECT url FROM galleries WHERE id = ?1", [id], |row| row.get(0)).optional()?;
        let Some(url) = url else { return Ok(None) };
        let trust = trust_in(&known_sources(db)?, &url);
        Ok((trust.is_none_or(|trust| trust.trust_level != TrustLevel::None)).then_some(url))
    };
    state.db.call(find).await?.map(Arc::from).ok_or_else(|| ApiError::not_found("gallery"))
}

/// Get a widget file. The browser may not talk to galleries itself, so it goes through us.
pub async fn widget(
    State(state): State<AppState>,
    _: Session,
    Path((source, id)): Path<(i64, String)>,
) -> ApiResult<Response> {
    if !is_widget_id(&id) {
        return Err(ApiError::not_found("widget"));
    }
    let url = source_url(&state, source).await?;
    let bytes = state.online.fetch(&format!("{url}/widgets/{id}.json"), MAX_WIDGET).await;
    let bytes = bytes.map_err(|error| ApiError::new(StatusCode::BAD_GATEWAY, error))?;
    let is_widget = serde_json::from_slice::<serde_json::Value>(&bytes)
        .is_ok_and(|file| file["format"] == "open-hrmonitor-widget" && file["config"].is_object());
    if !is_widget {
        return Err(ApiError::new(StatusCode::BAD_GATEWAY, "The gallery sent something that is not a widget."));
    }
    Ok(([("Content-Type", "application/json")], bytes).into_response())
}

/// Why a gallery did not do what it was asked for.
struct Refusal {
    /// Nothing when it could not be reached.
    status: Option<StatusCode>,
    reason: String,
}

impl From<Refusal> for ApiError {
    fn from(refusal: Refusal) -> Self {
        // Not the status of the gallery: a 401 would look as if the owner was signed out of the dashboard.
        let status = refusal.status.map_or(StatusCode::BAD_GATEWAY, |_| StatusCode::BAD_REQUEST);
        Self::new(status, refusal.reason)
    }
}

/// Talk to a gallery and get its short answer.
async fn ask(request: reqwest::RequestBuilder) -> Result<(StatusCode, Vec<u8>), Refusal> {
    let unreachable = |reason| Refusal { status: None, reason };
    let response = request.send().await.map_err(|error| unreachable(explain(&error)))?;
    let status = response.status();
    let answer = read(response, 4096).await;
    if status.is_success() {
        return Ok((status, answer.map_err(unreachable)?));
    }
    #[derive(Deserialize)]
    struct Problem {
        error: String,
    }
    let problem = serde_json::from_slice::<Problem>(&answer.unwrap_or_default()).ok();
    let mut reason =
        problem.map_or_else(|| format!("The gallery refused it ({}).", status.as_u16()), |problem| problem.error);
    shorten(&mut reason, 200);
    Err(Refusal { status: Some(status), reason })
}

/// Hand in a widget. The gallery decides what happens with it.
pub async fn submit(
    State(state): State<AppState>,
    _: Session,
    Path(source): Path<i64>,
    body: Bytes,
) -> ApiResult<StatusCode> {
    let url = source_url(&state, source).await?;
    let mut request = state.online.web.post(format!("{url}/widgets")).header("Content-Type", "application/json");
    let token = state.db.call(move |db| token_for(db, source)).await?;
    if let Some(token) = &token {
        request = request.bearer_auth(token);
    }
    match ask(request.body(body)).await {
        Ok(_) => Ok(StatusCode::NO_CONTENT),
        Err(refusal) if token.is_some() && refusal.status == Some(StatusCode::UNAUTHORIZED) => {
            forget(&state, source).await?;
            Err(ApiError::bad_request("The gallery has signed you out. Sign in there again."))
        }
        Err(refusal) => Err(refusal.into()),
    }
}

// Accounts on galleries. The gallery gives us a code, the owner confirms it on its website, and we get a token.
// That way, nobody has to type the password of a gallery in here.

fn token_for(db: &Connection, gallery: i64) -> rusqlite::Result<Option<String>> {
    db.query_row("SELECT token FROM gallery_accounts WHERE gallery_id = ?1", [gallery], |row| row.get(0)).optional()
}

async fn forget(state: &AppState, gallery: i64) -> ApiResult<()> {
    state.db.call(move |db| db.execute("DELETE FROM gallery_accounts WHERE gallery_id = ?1", [gallery])).await?;
    state.hub.send(Event::OnlineChanged);
    Ok(())
}

/// Sign out of a gallery. It hears about that if it can be reached, but nobody waits for it.
async fn leave(state: &AppState, gallery: i64) -> ApiResult<()> {
    let Some(token) = state.db.call(move |db| token_for(db, gallery)).await? else { return Ok(()) };
    if let Ok(url) = source_url(state, gallery).await {
        tokio::spawn(ask(state.online.web.delete(format!("{url}/api/session")).bearer_auth(token)));
    }
    forget(state, gallery).await
}

#[derive(Serialize, Deserialize)]
pub struct Connecting {
    /// What the owner enters on the website of the gallery.
    code: String,
    /// What we ask for the token with.
    secret: String,
    /// Where to enter the code.
    #[serde(default)]
    url: String,
}

pub async fn connect(State(state): State<AppState>, _: Session, Path(id): Path<i64>) -> ApiResult<Json<Connecting>> {
    let url = source_url(&state, id).await?;
    let (_, answer) = ask(state.online.web.post(format!("{url}/api/connect"))).await?;
    let mut connecting: Connecting = serde_json::from_slice(&answer).map_err(|_| no_accounts())?;
    shorten(&mut connecting.code, 20);
    connecting.url = format!("{url}/account#connect");
    Ok(Json(connecting))
}

fn no_accounts() -> ApiError {
    ApiError::new(StatusCode::BAD_GATEWAY, "This gallery has no accounts that work with this dashboard.")
}

#[derive(Serialize, Deserialize)]
pub struct Secret {
    secret: String,
}

#[derive(Serialize)]
pub struct Finished {
    /// Nothing as long as the owner has not confirmed the code.
    account: Option<String>,
}

pub async fn finish(
    State(state): State<AppState>,
    _: Session,
    Path(id): Path<i64>,
    Json(body): Json<Secret>,
) -> ApiResult<Json<Finished>> {
    #[derive(Deserialize)]
    struct Account {
        name: String,
        token: String,
    }
    let url = source_url(&state, id).await?;
    let request = state.online.web.post(format!("{url}/api/connect/finish")).header("Content-Type", "application/json");
    let (status, answer) = ask(request.body(serde_json::to_vec(&body).map_err(ApiError::internal)?)).await?;
    if status == StatusCode::ACCEPTED {
        return Ok(Json(Finished { account: None }));
    }
    let Account { mut name, token } = serde_json::from_slice(&answer).map_err(|_| no_accounts())?;
    shorten(&mut name, 40);
    if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(no_accounts());
    }
    let account = Some(name.clone());
    let save = "INSERT OR REPLACE INTO gallery_accounts (gallery_id, name, token) VALUES (?1, ?2, ?3)";
    state.db.call(move |db| db.execute(save, params![id, name, token])).await?;
    state.hub.send(Event::OnlineChanged);
    Ok(Json(Finished { account }))
}

pub async fn sign_out(State(state): State<AppState>, _: Session, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    leave(&state, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_own_list_is_valid_and_comments_are_fine() {
        let known = parse_known(KNOWN_SOURCES).unwrap();
        assert!(known.iter().all(|one| one.confidence <= 99 && clean_url(&one.url).as_ref() == Ok(&one.url)));
        let text = r#"
            [{ "url": "https://good.example", "trust_level": "medium", "confidence": 80 }] // TRUSTWORTHY
            [{ "url": "https://good.example/evil", "trust_level": "none", "confidence": 99, "reason": "Steals passwords." }] // UNTRUSTWORTHY"#;
        let known = parse_known(text).unwrap();
        let level = |url: &str| trust_in(&known, url).map(|one| one.trust_level);
        assert_eq!(level("https://good.example/widgets"), Some(TrustLevel::Medium));
        assert_eq!(level("https://good.example/evil/x"), Some(TrustLevel::None), "the worst one wins");
        assert_eq!(level("https://good.example.org"), None, "another site with a similar name");
        assert!(parse_known("<html>").is_none());
    }

    #[test]
    fn addresses_are_brought_into_one_form() {
        assert_eq!(clean_url(" https://a.example/x/gallery.json?y#z ").unwrap(), "https://a.example/x");
        assert_eq!(clean_url("https://a.example/").unwrap(), "https://a.example");
        assert_eq!(clean_url("http://localhost:8787").unwrap(), "http://localhost:8787");
        assert_eq!(clean_url("http://192.168.1.4:80/").unwrap(), "http://192.168.1.4");
        for bad in ["http://a.example", "file:///etc/passwd", "a.example", "https://me:secret@a.example", ""] {
            assert!(clean_url(bad).is_err(), "{bad}");
        }
    }
}
