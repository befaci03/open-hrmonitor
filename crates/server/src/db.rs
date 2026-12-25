//! SQLite storage. One writer connection behind a mutex is plenty for a few samples a second.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use hrm_protocol::{Alert, BPM_RANGE, DeviceKind, Sample, WidgetConfig, Zones};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::error::ApiResult;
use crate::hub::Tuning;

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
CREATE INDEX IF NOT EXISTS samples_by_time ON samples (ts);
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
PRAGMA user_version = 1;
";

#[derive(Clone)]
pub struct Db {
    connection: Arc<Mutex<Connection>>,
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
            config: serde_json::from_str(&config).unwrap_or_default(),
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
        Tuning { smoothing: self.smoothing.into(), preferred_device: self.preferred_device }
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

impl Db {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let connection = Connection::open(path)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        connection.pragma_update(None, "foreign_keys", true)?;
        connection.execute_batch(SCHEMA)?;
        Ok(Self { connection: Arc::new(Mutex::new(connection)), path: path.to_owned() })
    }

    /// Run a query off the async runtime.
    pub async fn call<T, F>(&self, query: F) -> ApiResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    {
        let connection = self.connection.clone();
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

pub fn load_settings(db: &Connection) -> rusqlite::Result<Settings> {
    let json: Option<String> = db.query_row("SELECT json FROM settings", [], |row| row.get(0)).optional()?;
    Ok(json.and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default())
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
    db.query_row(&format!("SELECT {} FROM widgets WHERE token = ?1", Widget::COLUMNS), [token], Widget::from_row)
        .optional()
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
    let points = db
        .prepare_cached(
            "SELECT (ts - ?1) / ?3 AS bucket, AVG(bpm), MIN(bpm), MAX(bpm) FROM samples
             WHERE ts BETWEEN ?1 AND ?2 AND (?4 IS NULL OR device_id = ?4)
             GROUP BY bucket ORDER BY bucket",
        )?
        .query_map(params![from, to, bucket_ms, device_id], |row| {
            Ok(HistoryPoint {
                ts: from + row.get::<_, i64>(0)? * bucket_ms + bucket_ms / 2,
                avg: row.get(1)?,
                min: row.get(2)?,
                max: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut history = History { from, to, bucket_ms, points, min: None, avg: None, max: None, zones: [0; 5] };
    let (mut total, mut count) = (0u64, 0u64);
    let mut statement = db.prepare_cached(
        "SELECT bpm, COUNT(*) FROM samples
         WHERE ts BETWEEN ?1 AND ?2 AND (?3 IS NULL OR device_id = ?3)
         GROUP BY bpm ORDER BY bpm",
    )?;
    let mut rows = statement.query(params![from, to, device_id])?;
    while let Some(row) = rows.next()? {
        let (bpm, readings): (u16, u32) = (row.get(0)?, row.get(1)?);
        history.min.get_or_insert(bpm);
        history.max = Some(bpm);
        history.zones[usize::from(zones.zone(bpm)) - 1] += readings;
        total += u64::from(bpm) * u64::from(readings);
        count += u64::from(readings);
    }
    history.avg = (count > 0).then(|| total as f64 / count as f64);
    Ok(history)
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
