//! SQLite storage. One writer connection behind a mutex is plenty for a few samples a second.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hrm_protocol::{Alert, BPM_RANGE, DeviceKind, Sample, WidgetConfig, Zones};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::error::ApiResult;
use crate::hub::Tuning;
use crate::integrations::{self, Integration};
use crate::obs::Obs;
use crate::rules::Rule;

/// Goes up with every change to the tables. Older servers refuse newer databases.
const SCHEMA_VERSION: i64 = 6;
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS settings (
    id   INTEGER PRIMARY KEY CHECK (id = 1),
    json TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS owner (
    id            INTEGER PRIMARY KEY CHECK (id = 1),
    username      TEXT NOT NULL,
    password_hash TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS sessions (
    token_hash BLOB PRIMARY KEY,
    expires_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS devices (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL,
    kind       TEXT NOT NULL,
    model      TEXT NOT NULL,
    token_hash BLOB NOT NULL UNIQUE,
    created_at INTEGER NOT NULL,
    last_seen  INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS samples (
    device_id INTEGER NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    ts        INTEGER NOT NULL,
    bpm       INTEGER NOT NULL,
    PRIMARY KEY (device_id, ts)
) STRICT, WITHOUT ROWID;
-- Holds everything a chart needs, so drawing one never touches the table itself.
DROP INDEX IF EXISTS samples_by_time;
CREATE INDEX IF NOT EXISTS samples_by_time_bpm ON samples (ts, bpm);
CREATE TABLE IF NOT EXISTS widgets (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL,
    token      TEXT NOT NULL UNIQUE,
    hook_token TEXT NOT NULL UNIQUE,
    device_id  INTEGER REFERENCES devices (id) ON DELETE SET NULL,
    config     TEXT NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS pictures (
    id         TEXT PRIMARY KEY,
    kind       TEXT NOT NULL,
    bytes      BLOB NOT NULL,
    still      BLOB,
    created_at INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS automations (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    name      TEXT NOT NULL,
    enabled   INTEGER NOT NULL,
    device_id INTEGER REFERENCES devices (id) ON DELETE SET NULL,
    rule      TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS obs (
    id       INTEGER PRIMARY KEY CHECK (id = 1),
    address  TEXT NOT NULL,
    password TEXT NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS integrations (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    name      TEXT NOT NULL,
    enabled   INTEGER NOT NULL,
    token     TEXT NOT NULL UNIQUE,
    device_id INTEGER REFERENCES devices (id) ON DELETE SET NULL,
    config    TEXT NOT NULL
) STRICT;
-- Galleries of widgets, with what they had to offer the last time we asked.
CREATE TABLE IF NOT EXISTS galleries (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    url       TEXT NOT NULL UNIQUE,
    catalog   TEXT,
    synced_at INTEGER,
    error     TEXT
) STRICT;
-- The list of known galleries. Without a row, nothing was ever loaded from the internet.
CREATE TABLE IF NOT EXISTS online (
    id        INTEGER PRIMARY KEY CHECK (id = 1),
    known     TEXT,
    synced_at INTEGER,
    error     TEXT
) STRICT;
-- Where the owner gets that list instead. Without a row, it is ours.
CREATE TABLE IF NOT EXISTS other_list (
    id  INTEGER PRIMARY KEY CHECK (id = 1),
    url TEXT NOT NULL
) STRICT;
-- Accounts of the owner on galleries. A token can send in widgets, and nothing else.
CREATE TABLE IF NOT EXISTS gallery_accounts (
    gallery_id INTEGER PRIMARY KEY REFERENCES galleries (id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    token      TEXT NOT NULL
) STRICT;
PRAGMA user_version = 6;
";

#[derive(Clone)]
pub struct Db {
    connection: Arc<Mutex<Connection>>,
    /// For charts, which may take a moment and must not hold up live readings.
    reader: Arc<Mutex<Connection>>,
    path: PathBuf,
}

#[derive(Clone, Debug, Serialize)]
pub struct Device {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub model: String,
    pub created_at: i64,
    pub last_seen: i64,
}

impl Device {
    const COLUMNS: &str = "id, name, kind, model, created_at, last_seen";

    fn from_row(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            name: row.get(1)?,
            kind: row.get(2)?,
            model: row.get(3)?,
            created_at: row.get(4)?,
            last_seen: row.get(5)?,
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Widget {
    pub id: i64,
    pub name: String,
    /// Kept readable on purpose: the dashboard has to show the overlay link again.
    /// It only ever grants read access to the current heart rate.
    pub token: String,
    /// Lets other apps trigger animations, and nothing else. Separate from `token`, because that
    /// one tends to end up in places where viewers may see it.
    pub hook_token: String,
    pub device_id: Option<i64>,
    pub config: WidgetConfig,
    /// Set when a Stream Deck looks at this widget through a link of its own.
    #[serde(skip)]
    pub integration_id: Option<i64>,
}

impl Widget {
    const COLUMNS: &str = "id, name, token, hook_token, device_id, config";

    fn from_row(row: &Row) -> rusqlite::Result<Self> {
        let config: String = row.get(5)?;
        Ok(Self {
            id: row.get(0)?,
            name: row.get(1)?,
            token: row.get(2)?,
            hook_token: row.get(3)?,
            device_id: row.get(4)?,
            config: parse_or_default(&config, "a widget"),
            integration_id: None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub zones: Zones,
    /// Number of readings to average before showing one.
    pub smoothing: u8,
    pub preferred_device: Option<i64>,
    /// Alert when the heart rate leaves this range. Zero turns that side off.
    pub alert_low: u16,
    pub alert_high: u16,
    pub alert_sound: bool,
    pub record_history: bool,
    /// Zero keeps readings forever.
    pub retention_days: u32,
    pub theme: Theme,
    /// Time span the dashboard opens with.
    pub default_range_minutes: u32,
    /// A break this long starts a new session.
    pub session_break_minutes: u16,
    /// Color of the dashboard, such as `#cf1f3c`. The usual red when empty.
    pub accent: String,
    pub clock_12h: bool,
    /// Such as `en` or `pt-BR`.
    pub language: String,
    pub week_starts_sunday: bool,
    /// How often to look for new widgets. Zero leaves it to the button.
    pub sync_hours: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            zones: Zones::default(),
            smoothing: 1,
            preferred_device: None,
            alert_low: 0,
            alert_high: 0,
            alert_sound: false,
            record_history: true,
            retention_days: 30,
            theme: Theme::Auto,
            default_range_minutes: 10,
            session_break_minutes: 5,
            accent: String::new(),
            clock_12h: false,
            language: "en".into(),
            week_starts_sunday: false,
            sync_hours: 0,
        }
    }
}

impl Settings {
    /// Explain what is wrong with these settings, if anything.
    pub fn validate(&self) -> Result<(), &'static str> {
        self.zones.validate()?;
        if !(1..=30).contains(&self.smoothing) {
            return Err("Smoothing must cover between 1 and 30 readings.");
        }
        if [self.alert_low, self.alert_high].iter().any(|limit| *limit != 0 && !BPM_RANGE.contains(limit)) {
            return Err("Alert limits must be between 25 and 250, or empty.");
        }
        if self.alert_low != 0 && self.alert_high != 0 && self.alert_low >= self.alert_high {
            return Err("The low alert must be below the high alert.");
        }
        if self.retention_days > 3650 {
            return Err("History can be kept for at most 3650 days, or 0 for forever.");
        }
        if !(1..=527_040).contains(&self.default_range_minutes) {
            return Err("Pick a time span between one minute and one year.");
        }
        if !(1..=240).contains(&self.session_break_minutes) {
            return Err("A new session can start after a break of 1 to 240 minutes.");
        }
        let is_color = |text: &str| {
            text.strip_prefix('#').is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
        };
        if self.sync_hours > 720 {
            return Err("Galleries can be synced at least once a month, or never.");
        }
        // It becomes part of a file name.
        if !(2..=12).contains(&self.language.len())
            || !self.language.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return Err("That is not a language.");
        }
        if !self.accent.is_empty() && !is_color(&self.accent) {
            return Err("The accent has to be a color such as #cf1f3c.");
        }
        Ok(())
    }

    pub fn alert(&self, bpm: u16) -> Option<Alert> {
        if self.alert_low != 0 && bpm < self.alert_low {
            Some(Alert::Low)
        } else if self.alert_high != 0 && bpm > self.alert_high {
            Some(Alert::High)
        } else {
            None
        }
    }

    pub fn tuning(&self) -> Tuning {
        Tuning {
            smoothing: self.smoothing.into(),
            preferred_device: self.preferred_device,
            session_gap_ms: self.session_gap_ms(),
        }
    }

    pub fn session_gap_ms(&self) -> i64 {
        i64::from(self.session_break_minutes) * 60_000
    }
}

#[derive(Debug, Serialize)]
pub struct HistoryPoint {
    pub ts: i64,
    pub avg: f64,
    pub min: u16,
    pub max: u16,
}

#[derive(Debug, Serialize)]
pub struct History {
    pub from: i64,
    pub to: i64,
    pub bucket_ms: i64,
    pub points: Vec<HistoryPoint>,
    pub min: Option<u16>,
    pub avg: Option<f64>,
    pub max: Option<u16>,
    /// Number of readings per effort zone, easiest first.
    pub zones: [u32; 5],
}

/// Statistics of a stretch of time.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Summary {
    pub min: Option<u16>,
    pub avg: Option<f64>,
    pub max: Option<u16>,
    pub readings: u32,
    /// Milliseconds in each effort zone, easiest first. Together they are the time measured.
    pub zones_ms: [i64; 5],
    #[serde(skip)]
    sum: u64,
}

impl Summary {
    fn add(&mut self, bpm: u16) {
        self.min = Some(self.min.map_or(bpm, |min| min.min(bpm)));
        self.max = Some(self.max.map_or(bpm, |max| max.max(bpm)));
        self.readings += 1;
        self.sum += u64::from(bpm);
        self.avg = Some(self.sum as f64 / f64::from(self.readings));
    }

    /// The heart stayed at about this rate until the next reading came.
    fn lasted(&mut self, bpm: u16, ms: i64, zones: &Zones) {
        self.zones_ms[usize::from(zones.zone(bpm)) - 1] += ms;
    }
}

/// One stretch of measuring without a long break.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Measurement {
    pub device_id: i64,
    pub from: i64,
    pub to: i64,
    #[serde(flatten)]
    pub summary: Summary,
}

impl Db {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        make_private(path)?;
        let connection = Connection::open(path)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        connection.pragma_update(None, "foreign_keys", true)?;
        let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        anyhow::ensure!(version <= SCHEMA_VERSION, "it was written by a newer version of this program");
        connection.execute_batch(SCHEMA)?;
        let reader = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
            reader: Arc::new(Mutex::new(reader)),
            path: path.to_owned(),
        })
    }

    /// Run a query off the async runtime.
    pub async fn call<T, F>(&self, query: F) -> ApiResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    {
        Self::run(self.connection.clone(), query).await
    }

    /// Like `call`, for slow queries that only read.
    pub async fn read<T, F>(&self, query: F) -> ApiResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    {
        Self::run(self.reader.clone(), query).await
    }

    async fn run<T, F>(connection: Arc<Mutex<Connection>>, query: F) -> ApiResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    {
        let result = tokio::task::spawn_blocking(move || {
            // A poisoned lock only means another query panicked; SQLite rolled it back.
            let mut guard = connection.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            query(&mut guard)
        })
        .await?;
        Ok(result?)
    }

    /// A separate read-only connection, for long reads that must not hold up live samples.
    pub fn open_reader(&self) -> rusqlite::Result<Connection> {
        Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_ONLY)
    }
}

/// Better to start with defaults than not at all, but never without a word.
fn parse_or_default<T: Default + serde::de::DeserializeOwned>(json: &str, what: &str) -> T {
    serde_json::from_str(json).unwrap_or_else(|error| {
        tracing::error!("{what} cannot be read, using the defaults: {error}");
        T::default()
    })
}

pub fn load_settings(db: &Connection) -> rusqlite::Result<Settings> {
    let json: Option<String> = db.query_row("SELECT json FROM settings", [], |row| row.get(0)).optional()?;
    Ok(json.map(|json| parse_or_default(&json, "the settings")).unwrap_or_default())
}

pub fn save_settings(db: &Connection, json: &str) -> rusqlite::Result<usize> {
    db.execute("INSERT OR REPLACE INTO settings (id, json) VALUES (1, ?1)", [json])
}

pub fn owner(db: &Connection) -> rusqlite::Result<Option<(String, String)>> {
    db.query_row("SELECT username, password_hash FROM owner", [], |row| Ok((row.get(0)?, row.get(1)?))).optional()
}

/// Write a consistent copy, even while a server is using the database.
pub fn backup(from: &Path, to: &Path) -> anyhow::Result<()> {
    // Created here, because SQLite would let every user of this computer read it.
    create_private_file(to)?;
    let copied = Connection::open_with_flags(from, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|db| db.execute("VACUUM INTO ?1", [to.to_string_lossy()]));
    if let Err(error) = copied {
        let _ = std::fs::remove_file(to);
        return Err(error.into());
    }
    Ok(())
}

/// Replace the database with a backup. Returns where the previous one went, if there was one.
///
/// Copying the file by hand is a trap: after a crash, SQLite finds the leftover `-wal` file of the old
/// database and quietly plays it back over the backup.
pub fn restore(backup_file: &Path, to: &Path) -> anyhow::Result<Option<PathBuf>> {
    check_backup(backup_file)?;
    let exists = to.exists();
    if exists {
        anyhow::ensure!(backup_file.canonicalize()? != to.canonicalize()?, "this is the database itself");
        anyhow::ensure!(!is_in_use(to), "the server is still running. Stop it first");
    }

    // The slow part comes first, so that running out of space changes nothing.
    let incoming = with_suffix(to, "-restoring");
    let _ = std::fs::remove_file(&incoming);
    backup(backup_file, &incoming)?;

    let previous = to.with_file_name(format!("before-restore-{}.db", crate::now_ms()));
    // Moved instead of copied, because a broken database is a good reason to be here. The files next to
    // it may exist without it, and would spoil the backup just the same.
    for suffix in ["-wal", "-shm", ""] {
        let file = with_suffix(to, suffix);
        if file.exists() {
            std::fs::rename(&file, with_suffix(&previous, suffix))?;
        }
    }
    std::fs::rename(&incoming, to)?;
    Ok(exists.then_some(previous))
}

fn check_backup(path: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(path.is_file(), "there is no such file");
    let version = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).and_then(|db| {
        db.query_row("SELECT count(*) FROM widgets", [], |_| Ok(()))?;
        db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
    });
    let Ok(version) = version else { anyhow::bail!("it is not a backup of this program") };
    anyhow::ensure!(version <= SCHEMA_VERSION, "it was written by a newer version of this program");
    Ok(())
}

/// Whether a server has this database open. Anything else that is wrong with it does not count.
fn is_in_use(path: &Path) -> bool {
    let attempt = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).and_then(|db| {
        db.busy_timeout(Duration::from_millis(500))?;
        db.execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE; ROLLBACK;")
    });
    let code = attempt.err().and_then(|error| error.sqlite_error_code());
    matches!(code, Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Keep other users of this computer out of the database, also when the folder is open to them.
/// SQLite gives the files it puts next to it the same permissions.
fn make_private(path: &Path) -> std::io::Result<()> {
    if !path.exists() {
        return create_private_file(path);
    }
    #[cfg(unix)]
    for suffix in ["", "-wal", "-shm"] {
        use std::os::unix::fs::PermissionsExt;
        let file = with_suffix(path, suffix);
        if let Ok(metadata) = std::fs::metadata(&file)
            && metadata.permissions().mode() & 0o077 != 0
        {
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600))?;
        }
    }
    Ok(())
}

/// Create an empty file that only we can read. Fails when it already exists.
fn create_private_file(path: &Path) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path).map(drop)
}

/// Returns false when an owner already exists.
pub fn create_owner(db: &Connection, username: &str, password_hash: &str) -> rusqlite::Result<bool> {
    let inserted = db.execute(
        "INSERT OR IGNORE INTO owner (id, username, password_hash) VALUES (1, ?1, ?2)",
        [username, password_hash],
    )?;
    Ok(inserted == 1)
}

/// Forget the account and sign everyone out. Devices, overlays and history stay.
pub fn reset_owner(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("DELETE FROM sessions; DELETE FROM owner;")
}

pub fn devices(db: &Connection) -> rusqlite::Result<Vec<Device>> {
    db.prepare(&format!("SELECT {} FROM devices ORDER BY id", Device::COLUMNS))?
        .query_map([], Device::from_row)?
        .collect()
}

pub fn device_by_token(db: &Connection, token_hash: &[u8]) -> rusqlite::Result<Option<i64>> {
    db.query_row("SELECT id FROM devices WHERE token_hash = ?1", [token_hash], |row| row.get(0)).optional()
}

pub fn device_token_hash(db: &Connection, id: i64) -> rusqlite::Result<Option<Vec<u8>>> {
    db.query_row("SELECT token_hash FROM devices WHERE id = ?1", [id], |row| row.get(0)).optional()
}

pub fn insert_device(
    db: &Connection,
    name: &str,
    kind: DeviceKind,
    model: &str,
    token_hash: &[u8],
    now: i64,
) -> rusqlite::Result<i64> {
    db.execute(
        "INSERT INTO devices (name, kind, model, token_hash, created_at, last_seen)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![name, kind.as_str(), model, token_hash, now],
    )?;
    Ok(db.last_insert_rowid())
}

/// Store readings, skipping the ones already known. Returns how many were new.
pub fn insert_samples(db: &mut Connection, device_id: i64, samples: &[Sample]) -> rusqlite::Result<usize> {
    let transaction = db.transaction()?;
    let mut inserted = 0;
    {
        let mut statement =
            transaction.prepare_cached("INSERT OR IGNORE INTO samples (device_id, ts, bpm) VALUES (?1, ?2, ?3)")?;
        for sample in samples {
            inserted += statement.execute(params![device_id, sample.ts, sample.bpm])?;
        }
    }
    transaction.commit()?;
    Ok(inserted)
}

pub fn widgets(db: &Connection) -> rusqlite::Result<Vec<Widget>> {
    db.prepare(&format!("SELECT {} FROM widgets ORDER BY id", Widget::COLUMNS))?
        .query_map([], Widget::from_row)?
        .collect()
}

pub fn widget_by_id(db: &Connection, id: i64) -> rusqlite::Result<Option<Widget>> {
    db.query_row(&format!("SELECT {} FROM widgets WHERE id = ?1", Widget::COLUMNS), [id], Widget::from_row).optional()
}

pub fn widget_by_token(db: &Connection, token: &str) -> rusqlite::Result<Option<Widget>> {
    let query = format!("SELECT {} FROM widgets WHERE token = ?1", Widget::COLUMNS);
    if let Some(widget) = db.query_row(&query, [token], Widget::from_row).optional()? {
        return Ok(Some(widget));
    }
    // Not the link of a widget, but maybe that of a Stream Deck.
    let Some(Integration { id, name, token, device_id, config: integrations::Config::Deck { widget_id }, .. }) =
        integration_by_token(db, token)?
    else {
        return Ok(None);
    };
    let shown = widget_id.map(|id| widget_by_id(db, id)).transpose()?.flatten();
    Ok(Some(Widget {
        id: shown.as_ref().map_or(0, |widget| widget.id),
        name,
        token,
        hook_token: String::new(),
        device_id: device_id.or(shown.as_ref().and_then(|widget| widget.device_id)),
        config: shown.map(|widget| widget.config).unwrap_or_default(),
        integration_id: Some(id),
    }))
}

#[derive(Clone, Debug, Serialize)]
pub struct Automation {
    pub id: i64,
    pub name: String,
    pub enabled: bool,
    /// Follow this device. `None` stands for whichever is measuring.
    pub device_id: Option<i64>,
    pub rule: Rule,
}

/// All automations. One that cannot be read is skipped: there is no harmless default for "do something".
pub fn automations(db: &Connection) -> rusqlite::Result<Vec<Automation>> {
    let mut statement = db.prepare_cached("SELECT id, name, enabled, device_id, rule FROM automations ORDER BY id")?;
    let rows = statement.query_map([], |row| {
        let (id, rule): (i64, String) = (row.get(0)?, row.get(4)?);
        let rule = serde_json::from_str(&rule)
            .inspect_err(|error| tracing::error!("automation {id} cannot be read and does not run: {error}"));
        let (name, enabled, device_id) = (row.get(1)?, row.get(2)?, row.get(3)?);
        Ok(rule.ok().map(|rule| Automation { id, name, enabled, device_id, rule }))
    })?;
    rows.filter_map(Result::transpose).collect()
}

pub fn switch_automation(db: &Connection, id: i64, enabled: bool) -> rusqlite::Result<usize> {
    db.execute("UPDATE automations SET enabled = ?2 WHERE id = ?1", params![id, enabled])
}

fn read_integration(row: &Row) -> rusqlite::Result<Option<Integration>> {
    let (id, config): (i64, String) = (row.get(0)?, row.get(5)?);
    let config = serde_json::from_str(&config)
        .inspect_err(|error| tracing::error!("integration {id} cannot be read and does not run: {error}"));
    let (name, enabled, token, device_id) = (row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?);
    Ok(config.ok().map(|config| Integration { id, name, enabled, token, device_id, config }))
}

pub fn integrations(db: &Connection) -> rusqlite::Result<Vec<Integration>> {
    let mut statement =
        db.prepare_cached("SELECT id, name, enabled, token, device_id, config FROM integrations ORDER BY id")?;
    let rows = statement.query_map([], read_integration)?;
    rows.filter_map(Result::transpose).collect()
}

/// Only while it is switched on.
pub fn integration_by_token(db: &Connection, token: &str) -> rusqlite::Result<Option<Integration>> {
    db.prepare_cached(
        "SELECT id, name, enabled, token, device_id, config FROM integrations WHERE token = ?1 AND enabled",
    )?
    .query_row([token], read_integration)
    .optional()
    .map(Option::flatten)
}

pub fn obs(db: &Connection) -> rusqlite::Result<Obs> {
    let read = |row: &Row| Ok(Obs { address: row.get(0)?, password: row.get(1)? });
    Ok(db.query_row("SELECT address, password FROM obs", [], read).optional()?.unwrap_or_default())
}

/// Without a password, the current one stays.
pub fn save_obs(db: &Connection, address: &str, password: Option<&str>) -> rusqlite::Result<usize> {
    db.execute(
        "INSERT INTO obs (id, address, password) VALUES (1, ?1, coalesce(?2, ''))
         ON CONFLICT (id) DO UPDATE SET address = ?1, password = coalesce(?2, password)",
        params![address, password],
    )
}

/// Summarise a time range into at most `buckets` points.
pub fn history(
    db: &Connection,
    device_id: Option<i64>,
    from: i64,
    to: i64,
    buckets: i64,
    zones: &Zones,
) -> rusqlite::Result<History> {
    let bucket_ms = ((to - from) / buckets).max(1000);
    let mut points: Vec<HistoryPoint> = Vec::with_capacity(buckets as usize + 1);
    // Readings per heart rate. All the statistics follow from this.
    let mut tally = [0u32; 1 + *BPM_RANGE.end() as usize];
    let (mut bucket, mut sum, mut count) = (-1, 0u64, 0u64);

    // One pass in order of time, straight from the index. A month has millions of rows.
    let mut statement = db.prepare_cached(
        "SELECT ts, bpm FROM samples WHERE ts BETWEEN ?1 AND ?2 AND (?3 IS NULL OR device_id = ?3) ORDER BY ts",
    )?;
    let mut rows = statement.query(params![from, to, device_id])?;
    while let Some(row) = rows.next()? {
        let (ts, bpm): (i64, u16) = (row.get(0)?, row.get(1)?);
        let Some(seen) = tally.get_mut(usize::from(bpm)) else { continue };
        *seen += 1;
        let current = (ts - from) / bucket_ms;
        if current != bucket {
            (bucket, sum, count) = (current, 0, 0);
            points.push(HistoryPoint { ts: from + bucket * bucket_ms + bucket_ms / 2, avg: 0.0, min: bpm, max: bpm });
        }
        sum += u64::from(bpm);
        count += 1;
        if let Some(point) = points.last_mut() {
            point.avg = sum as f64 / count as f64;
            point.min = point.min.min(bpm);
            point.max = point.max.max(bpm);
        }
    }

    let mut history = History { from, to, bucket_ms, points, min: None, avg: None, max: None, zones: [0; 5] };
    let (mut total, mut readings) = (0u64, 0u64);
    for (bpm, &seen) in (0u16..).zip(&tally).filter(|(_, seen)| **seen > 0) {
        history.min.get_or_insert(bpm);
        history.max = Some(bpm);
        history.zones[usize::from(zones.zone(bpm)) - 1] += seen;
        total += u64::from(bpm) * u64::from(seen);
        readings += u64::from(seen);
    }
    history.avg = (readings > 0).then_some(total as f64 / readings as f64);
    Ok(history)
}

/// Summarise the days that begin at `starts`. The last one is where the last day ends.
pub fn days(db: &Connection, starts: &[i64], gap_ms: i64, zones: &Zones) -> rusqlite::Result<Vec<Summary>> {
    let mut days = vec![Summary::default(); starts.len().saturating_sub(1)];
    let (Some(first), Some(end)) = (starts.first(), starts.last()) else { return Ok(days) };
    let mut statement = db.prepare_cached("SELECT ts, bpm FROM samples WHERE ts >= ?1 AND ts < ?2 ORDER BY ts")?;
    let mut rows = statement.query([first, end])?;
    let mut day = 0;
    let mut last: Option<(i64, u16)> = None;
    while let Some(row) = rows.next()? {
        let (ts, bpm): (i64, u16) = (row.get(0)?, row.get(1)?);
        // What lies between two readings counts for the day of the first one.
        if let Some((before, bpm)) = last.filter(|(before, _)| ts - before <= gap_ms) {
            days[day].lasted(bpm, ts - before, zones);
        }
        while ts >= starts[day + 1] {
            day += 1;
        }
        days[day].add(bpm);
        last = Some((ts, bpm));
    }
    Ok(days)
}

/// Longest session that is found from its start to its end.
const LONGEST_SESSION_MS: i64 = 24 * 3_600_000;

/// The sessions that began in a time range, also when they went on after it.
pub fn measurements(
    db: &Connection,
    from: i64,
    to: i64,
    gap_ms: i64,
    zones: &Zones,
) -> rusqlite::Result<Vec<Measurement>> {
    // Start early enough to know whether the first readings belong to something that was already going on.
    let mut statement = db.prepare_cached(
        "SELECT ts, bpm, device_id FROM samples INDEXED BY samples_by_time_bpm WHERE ts >= ?1 AND ts < ?2 ORDER BY ts",
    )?;
    let mut rows = statement.query([from - gap_ms - 1, to + LONGEST_SESSION_MS])?;
    let mut open: HashMap<i64, (Measurement, u16)> = HashMap::new();
    let mut done = Vec::new();
    while let Some(row) = rows.next()? {
        let (ts, bpm, device_id): (i64, u16, i64) = (row.get(0)?, row.get(1)?, row.get(2)?);
        if let Some((current, last)) = open.get_mut(&device_id) {
            if ts - current.to <= gap_ms {
                current.summary.lasted(*last, ts - current.to, zones);
                current.summary.add(bpm);
                (current.to, *last) = (ts, bpm);
                continue;
            }
            done.extend(open.remove(&device_id).map(|(finished, _)| finished));
        }
        // Nothing that begins from here on is of interest, and once all others ended, we are done.
        if ts >= to {
            if open.is_empty() {
                break;
            }
            continue;
        }
        let mut summary = Summary::default();
        summary.add(bpm);
        open.insert(device_id, (Measurement { device_id, from: ts, to: ts, summary }, bpm));
    }
    done.extend(open.into_values().map(|(unfinished, _)| unfinished));
    done.retain(|one| one.from >= from);
    done.sort_by_key(|one| one.from);
    Ok(done)
}

/// Rows to delete at a time.
const DELETE_BATCH: i64 = 5_000;

/// Delete readings of one device, or of all of them, up to a point in time.
pub async fn delete_samples(db: &Db, device_id: Option<i64>, before: i64) -> ApiResult<usize> {
    let owners = match device_id {
        Some(id) => vec![id],
        None => db.call(|db| Ok(devices(db)?.iter().map(|device| device.id).collect())).await?,
    };
    let mut total = 0;
    for owner in owners {
        loop {
            let (removed, more) = db.call(move |db| delete_batch(db, owner, before)).await?;
            total += removed;
            if !more {
                break;
            }
            // The lock is not fair: without a pause, we would grab it again before anyone waiting does.
            tokio::time::sleep(Duration::from_millis(3)).await;
        }
    }
    Ok(total)
}

/// Delete the oldest readings of a device. Returns how many, and whether there are more.
fn delete_batch(db: &Connection, device_id: i64, before: i64) -> rusqlite::Result<(usize, bool)> {
    let next: Option<i64> = db
        .prepare_cached("SELECT ts FROM samples WHERE device_id = ?1 AND ts < ?2 ORDER BY ts LIMIT 1 OFFSET ?3")?
        .query_row([device_id, before, DELETE_BATCH], |row| row.get(0))
        .optional()?;
    let removed = db
        .prepare_cached("DELETE FROM samples WHERE device_id = ?1 AND ts < ?2")?
        .execute([device_id, next.unwrap_or(before)])?;
    Ok((removed, next.is_some()))
}

/// Which widget a trigger link belongs to.
pub fn widget_by_hook(db: &Connection, hook_token: &str) -> rusqlite::Result<Option<i64>> {
    db.query_row("SELECT id FROM widgets WHERE hook_token = ?1", [hook_token], |row| row.get(0)).optional()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_db() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let connection = Connection::open(dir.path().join("test.db")).unwrap();
        connection.pragma_update(None, "foreign_keys", true).unwrap();
        connection.execute_batch(SCHEMA).unwrap();
        (dir, connection)
    }

    #[test]
    fn history_is_bucketed_and_idempotent() {
        let (_dir, mut db) = test_db();
        let id = insert_device(&db, "Watch", DeviceKind::WearOs, "", b"hash", 0).unwrap();
        let samples: Vec<Sample> = (0..100u16).map(|i| Sample { ts: i64::from(i) * 1000, bpm: 100 + i }).collect();
        assert_eq!(insert_samples(&mut db, id, &samples).unwrap(), 100);
        assert_eq!(insert_samples(&mut db, id, &samples).unwrap(), 0);

        let zones = Zones { max_hr: 200, ..Default::default() };
        let history = history(&db, Some(id), 0, 100_000, 10, &zones).unwrap();
        assert_eq!(history.points.len(), 10);
        assert_eq!((history.min, history.max), (Some(100), Some(199)));
        assert_eq!(history.avg, Some(149.5));
        assert_eq!(history.zones, [20, 20, 20, 20, 20]);
    }

    #[test]
    fn days_and_sessions_are_told_apart() {
        const MINUTE: i64 = 60_000;
        let (_dir, mut db) = test_db();
        let zones = Zones { max_hr: 200, ..Default::default() };
        let watch = insert_device(&db, "Watch", DeviceKind::WearOs, "", b"a", 0).unwrap();
        let strap = insert_device(&db, "Strap", DeviceKind::WearOs, "", b"b", 0).unwrap();
        let every_minute = |from: i64, to: i64, bpm: u16| -> Vec<Sample> {
            (from..=to).map(|minute| Sample { ts: minute * MINUTE, bpm }).collect()
        };
        // One before the range, one across midnight at minute 100, and one with another device meanwhile.
        for (device, samples) in
            [(watch, every_minute(0, 20, 60)), (watch, every_minute(90, 110, 190)), (strap, every_minute(95, 97, 100))]
        {
            insert_samples(&mut db, device, &samples).unwrap();
        }
        let found = measurements(&db, 10 * MINUTE, 100 * MINUTE, 5 * MINUTE, &zones).unwrap();
        let spans: Vec<_> = found.iter().map(|one| (one.device_id, one.from / MINUTE, one.to / MINUTE)).collect();
        assert_eq!(spans, [(watch, 90, 110), (strap, 95, 97)], "the first one began before the range");
        assert_eq!(found[0].summary.zones_ms, [0, 0, 0, 0, 20 * MINUTE]);
        assert_eq!(found[1].summary.avg, Some(100.0));
        assert!(measurements(&db, 100 * MINUTE, 200 * MINUTE, 5 * MINUTE, &zones).unwrap().is_empty());

        let days = days(&db, &[0, 50 * MINUTE, 100 * MINUTE, 150 * MINUTE], 5 * MINUTE, &zones).unwrap();
        assert_eq!((days[0].min, days[0].max, days[0].readings), (Some(60), Some(60), 21));
        assert_eq!(days[0].zones_ms.iter().sum::<i64>(), 20 * MINUTE, "breaks do not count");
        assert_eq!((days[1].min, days[1].max), (Some(100), Some(190)));
        assert_eq!(days[2].readings, 11);
    }

    #[tokio::test]
    async fn old_readings_go_in_batches_and_the_rest_stays() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("test.db")).unwrap();
        db.call(|db| {
            let id = insert_device(db, "Watch", DeviceKind::WearOs, "", b"hash", 0)?;
            let samples: Vec<_> = (0..50_000).map(|ts| Sample { ts, bpm: 80 }).collect();
            insert_samples(db, id, &samples)
        })
        .await
        .unwrap();
        assert_eq!(delete_samples(&db, Some(7), i64::MAX).await.unwrap(), 0);
        assert_eq!(delete_samples(&db, None, 45_000).await.unwrap(), 45_000);
        let left: i64 = db.read(|db| db.query_row("SELECT COUNT(*) FROM samples", [], |row| row.get(0))).await.unwrap();
        assert_eq!(left, 5_000);
    }

    #[test]
    fn a_database_from_the_future_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        drop(Db::open(&path).unwrap());
        assert!(Db::open(&path).is_ok(), "opening it again is fine");
        Connection::open(&path).unwrap().pragma_update(None, "user_version", SCHEMA_VERSION + 1).unwrap();
        assert!(Db::open(&path).is_err());
    }

    #[test]
    fn deleting_a_device_drops_its_samples_and_frees_its_widgets() {
        let (_dir, mut db) = test_db();
        let id = insert_device(&db, "Watch", DeviceKind::WearOs, "", b"hash", 0).unwrap();
        insert_samples(&mut db, id, &[Sample { ts: 1, bpm: 80 }]).unwrap();
        db.execute(
            "INSERT INTO widgets (name, token, hook_token, device_id, config, created_at) VALUES ('w', 't', 'h', ?1, '{}', 0)",
            [id],
        )
        .unwrap();

        db.execute("DELETE FROM devices WHERE id = ?1", [id]).unwrap();
        assert_eq!(widget_by_token(&db, "t").unwrap().unwrap().device_id, None);
        let left: i64 = db.query_row("SELECT COUNT(*) FROM samples", [], |row| row.get(0)).unwrap();
        assert_eq!(left, 0);
    }
}
