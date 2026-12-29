pub mod api;
pub mod assets;
pub mod auth;
pub mod automations;
pub mod db;
pub mod discord;
pub mod error;
pub mod hub;
pub mod integrations;
pub mod network;
pub mod obs;
pub mod online;
pub mod packed;
pub mod pictures;
pub mod rtc;
pub mod rules;
pub mod ws;

use std::net::{Ipv4Addr, SocketAddr};
use std::ops::Deref;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::middleware::{from_fn_with_state, map_response};
use axum::routing::{delete, get, post, put};

use crate::db::{Db, Settings};
use crate::error::{ApiError, ApiResult};

/// How the server was started.
#[derive(Clone, Debug)]
pub struct Options {
    /// Where the server listens. Tells devices which address to use.
    pub listen: SocketAddr,
    /// Trust the headers of a reverse proxy that runs elsewhere on this network.
    pub behind_proxy: bool,
    /// Answer visitors from the internet although nothing is encrypted.
    pub allow_public_http: bool,
    /// List of known widget galleries.
    pub sources_url: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            listen: SocketAddr::from((Ipv4Addr::LOCALHOST, hrm_protocol::DEFAULT_PORT)),
            behind_proxy: false,
            allow_public_http: false,
            sources_url: online::KNOWN_SOURCES_URL.into(),
        }
    }
}

/// Everything request handlers share. Cheap to clone.
#[derive(Clone)]
pub struct AppState(Arc<Shared>);

pub struct Shared {
    pub db: Db,
    pub hub: Arc<hub::Hub>,
    pub settings: RwLock<Arc<Settings>>,
    pub pairing: auth::Pairing,
    pub logins: auth::LoginLimiter,
    pub triggers: api::TriggerLimiter,
    pub outbox: automations::Outbox,
    pub links: integrations::Links,
    pub online: online::Online,
    /// Printed to the console on first run. Whoever can read it may create the account.
    pub setup_token: Mutex<Option<String>>,
    pub options: Options,
}

impl Deref for AppState {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.0
    }
}

impl AppState {
    pub async fn new(db: Db, options: Options) -> anyhow::Result<Self> {
        let (settings, has_owner) = db
            .call(|db| Ok((db::load_settings(db)?, db::owner(db)?.is_some())))
            .await
            .map_err(|error| anyhow::anyhow!(error.message))?;
        let hub = Arc::new(hub::Hub::default());
        hub.tune(settings.tuning());
        Ok(Self(Arc::new(Shared {
            db,
            hub,
            settings: RwLock::new(Arc::new(settings)),
            pairing: auth::Pairing::default(),
            logins: auth::LoginLimiter::default(),
            triggers: api::TriggerLimiter::default(),
            outbox: automations::Outbox::new()?,
            links: integrations::Links::default(),
            online: online::Online::new()?,
            setup_token: Mutex::new((!has_owner).then(auth::random_token)),
            options,
        })))
    }

    pub fn settings(&self) -> Arc<Settings> {
        self.settings.read().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
    }

    /// Save settings and make every open screen follow.
    pub async fn apply_settings(&self, settings: Settings) -> ApiResult<()> {
        let json = serde_json::to_string(&settings).map_err(ApiError::internal)?;
        self.db.call(move |db| db::save_settings(db, &json)).await?;
        self.hub.tune(settings.tuning());
        *self.settings.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = Arc::new(settings);
        self.hub.send(hub::Event::SettingsChanged);
        Ok(())
    }

    pub fn setup_token(&self) -> Option<String> {
        self.setup_token.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis() as i64)
}

pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/status", get(api::status))
        .route("/setup", post(api::setup))
        .route("/login", post(api::login))
        .route("/logout", post(api::logout))
        .route("/password", post(api::change_password))
        .route("/sessions/end-others", post(api::end_other_sessions))
        .route("/network", get(api::network))
        .route("/settings", get(api::get_settings).put(api::put_settings))
        .route("/pairing", post(api::start_pairing).delete(api::cancel_pairing))
        .route("/prove", get(api::prove))
        .route("/devices", get(api::list_devices))
        .route("/devices/{id}", put(api::rename_device).delete(api::delete_device))
        .route("/widgets", get(api::list_widgets).post(api::create_widget))
        .route("/widgets/preview", post(api::preview_widget))
        .route("/widgets/{id}", put(api::update_widget).delete(api::delete_widget))
        .route("/widgets/{id}/rotate", post(api::rotate_widget))
        .route("/automations", get(automations::list).post(automations::create))
        .route("/automations/try", post(automations::try_out))
        .route("/automations/{id}", put(automations::update).delete(automations::delete))
        .route("/online", get(online::show))
        .route("/online/sync", post(online::sync_now))
        .route("/online/list", put(online::change_list))
        .route("/online/check", post(online::check_source))
        .route("/online/sources", post(online::add_source))
        .route("/online/sources/{id}", delete(online::remove_source))
        .route("/online/sources/{id}/account", post(online::connect).put(online::finish).delete(online::sign_out))
        .route("/gallery", get(online::widgets))
        .route("/gallery/{source}/{id}", get(online::widget))
        .route("/gallery/{source}", post(online::submit).layer(DefaultBodyLimit::max(4 * 1024 * 1024)))
        .route("/integrations", get(integrations::list).post(integrations::create))
        .route("/integrations/{id}", put(integrations::update).delete(integrations::delete))
        .route("/integrations/{id}/rotate", post(integrations::rotate))
        .route("/obs", get(automations::get_obs).put(automations::put_obs))
        .route("/obs/scenes", get(automations::obs_scenes))
        .route("/pictures", post(pictures::upload).layer(DefaultBodyLimit::max(pictures::MAX_UPLOAD)))
        .route("/sounds", post(pictures::upload_sound).layer(DefaultBodyLimit::max(pictures::MAX_UPLOAD)))
        .route("/pictures/{id}/still", put(pictures::upload_still))
        .route("/history", get(api::history).delete(api::clear_history))
        .route("/days", get(api::days))
        .route("/measurements", get(api::measurements).delete(api::delete_measurement))
        .route("/export.csv", get(api::export_csv))
        .fallback(api::unknown_route)
        .layer(DefaultBodyLimit::max(1024 * 1024))
        .layer(from_fn_with_state(state.clone(), auth::reject_cross_site));

    Router::new()
        .nest("/api", api)
        .route("/ws/device", get(ws::device))
        .route("/ws/live", get(ws::live))
        .route("/ws/widget", get(ws::widget))
        .route("/ws/integration/{token}", get(integrations::websocket))
        .route(
            "/rtc/{token}",
            post(integrations::webrtc)
                .options(async || StatusCode::NO_CONTENT)
                .layer(map_response(integrations::allow_any_page)),
        )
        .route("/w/{token}", get(assets::widget_page))
        .route("/w/{token}/bpm.json", get(api::widget_json))
        .route("/w/{token}/bpm.txt", get(api::widget_text))
        .route("/hook/{token}/{event}", get(api::trigger).post(api::trigger))
        .route("/i/{id}", get(pictures::show))
        .route("/frame", get(assets::code_frame))
        .route("/healthz", get(|| async { "ok" }))
        .route("/", get(assets::dashboard_page))
        .route("/favicon.ico", get(assets::favicon))
        .route("/assets/{*path}", get(assets::asset))
        .layer(from_fn_with_state(state.clone(), auth::refuse_plain_internet))
        .layer(map_response(assets::security_headers))
        .with_state(state)
}

/// Notice when a device stops sending, so nobody has to wait for a reading that never comes.
pub async fn run_watch(state: AppState) {
    let mut every = tokio::time::interval(Duration::from_secs(1));
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        every.tick().await;
        state.hub.look_after_quiet_devices(now_ms());
    }
}

/// Drop readings past the retention period and dead sessions, once an hour.
pub async fn run_housekeeping(state: AppState) {
    let mut hourly = tokio::time::interval(Duration::from_secs(3600));
    loop {
        hourly.tick().await;
        let now = now_ms();
        let retention_days = state.settings().retention_days;
        let _ = state
            .db
            .call(move |db| {
                db.execute("DELETE FROM sessions WHERE expires_at < ?1", [now])?;
                pictures::drop_unused(db, now)
            })
            .await;
        if retention_days == 0 {
            continue; // Zero means keep everything.
        }
        let oldest = now - i64::from(retention_days) * 86_400_000;
        if let Ok(removed @ 1..) = db::delete_samples(&state.db, None, oldest).await {
            tracing::info!("removed {removed} readings older than {retention_days} days");
        }
    }
}
