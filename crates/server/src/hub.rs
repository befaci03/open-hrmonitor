//! Keeps track of what every source is measuring and fans it out to dashboards and widgets.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use hrm_protocol::Sample;
use tokio::sync::broadcast;

use crate::auth::TokenHash;

/// How long the active source keeps its spot after going quiet. Without this, wearing a watch
/// and a band at once would make widgets flicker between the two.
const ACTIVE_GRACE_MS: i64 = 10_000;
/// Unless the settings say otherwise.
const SESSION_GAP_MS: i64 = 5 * 60_000;
const RECENT_MS: i64 = 5 * 60_000;
/// Readings are never from the future, unless the clock moved.
const CLOCK_SLACK_MS: i64 = 2_000;
/// Bounds memory if a device floods us with readings.
const MAX_RECENT: usize = 1200;
/// Readings from longer ago arrive late, so they do not prove that somebody is measuring now.
const LIVE_MS: i64 = 60_000;
/// Variability is measured over this long, and needs at least this many beats.
const HRV_WINDOW_MS: i64 = 60_000;
const HRV_MIN_BEATS: usize = 20;

/// What to put on screen for a source right now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Current {
    pub ts: i64,
    pub bpm: u16,
    pub min: u16,
    pub avg: u16,
    pub max: u16,
    pub hrv: Option<u16>,
    pub battery: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    Sample {
        device_id: i64,
        current: Current,
        active: bool,
    },
    Idle {
        device_id: i64,
        was_active: bool,
    },
    DevicesChanged,
    BatteryChanged {
        device_id: i64,
        battery: Battery,
    },
    DeviceRevoked(i64),
    WidgetChanged(i64),
    /// Another app called the trigger link of a widget.
    Triggered {
        widget_id: i64,
        name: Arc<str>,
    },
    /// An automation has something to say on the dashboard.
    Notice(Arc<str>),
    /// Somebody created, changed or removed an integration.
    IntegrationsEdited,
    /// An app connected to an integration or left it, or something went wrong there.
    IntegrationsChanged,
    /// Galleries were added, removed or synced.
    OnlineChanged,
    /// An app has something to say through its integration.
    Signalled {
        integration_id: i64,
        name: Arc<str>,
    },
    /// An automation has something to say to an app.
    Sent {
        integration_id: i64,
        name: Arc<str>,
        text: Arc<str>,
    },
    /// Somebody created, changed or removed an automation.
    AutomationsEdited,
    /// An automation started, ended or finished a run.
    AutomationsChanged,
    /// Every viewer should reload what it knows about settings and widgets.
    SettingsChanged,
    SessionEnded(TokenHash),
    /// Every session except this one ended.
    OtherSessionsEnded(TokenHash),
}

/// The settings that influence which reading is shown.
#[derive(Clone, Copy, Debug)]
pub struct Tuning {
    /// Show the average of this many readings.
    pub smoothing: usize,
    /// This device wins whenever it has something recent to say.
    pub preferred_device: Option<i64>,
    /// A pause this long starts a new session, with fresh minimum, average and maximum.
    pub session_gap_ms: i64,
}

impl Default for Tuning {
    fn default() -> Self {
        Self { smoothing: 1, preferred_device: None, session_gap_ms: SESSION_GAP_MS }
    }
}

struct Source {
    recent: VecDeque<Sample>,
    min: u16,
    max: u16,
    total: u64,
    count: u64,
    idle: bool,
    /// Times between beats, with the moment they arrived.
    beats: VecDeque<(i64, u16)>,
}

/// Tells devices that measure from those that are only connected.
#[derive(Clone, Copy, Debug)]
struct Pace {
    heard_at: i64,
    /// Usual time between two readings.
    every: i64,
}

impl Pace {
    /// Devices may send every second or every half a minute, so judge them by their own habits.
    fn is_quiet(&self, now: i64) -> bool {
        now - self.heard_at > (self.every * 5 / 2).clamp(8_000, 90_000)
    }
}

impl Source {
    fn new() -> Self {
        Self { recent: VecDeque::new(), min: u16::MAX, max: 0, total: 0, count: 0, idle: true, beats: VecDeque::new() }
    }

    fn push_beats(&mut self, now: i64, beats: &[u16]) {
        // 300 to 2000 ms is 200 to 30 BPM. The rest are beats that the sensor missed or made up.
        self.beats.extend(beats.iter().filter(|beat| (300..=2000).contains(*beat)).map(|beat| (now, *beat)));
        while self.beats.len() > 400 || self.beats.front().is_some_and(|(at, _)| now - at > HRV_WINDOW_MS) {
            self.beats.pop_front();
        }
    }

    /// RMSSD: how much one beat differs from the next.
    fn hrv(&self) -> Option<u16> {
        if self.beats.len() < HRV_MIN_BEATS {
            return None;
        }
        let steps =
            self.beats.iter().zip(self.beats.iter().skip(1)).map(|((_, a), (_, b))| f64::from(*a) - f64::from(*b));
        // A step this large is a skipped beat and would drown everything else.
        let steps: Vec<f64> = steps.filter(|step| step.abs() < 250.0).collect();
        let mean = steps.iter().map(|step| step * step).sum::<f64>() / steps.len().max(1) as f64;
        Some(mean.sqrt().round() as u16)
    }

    fn latest_ts(&self) -> Option<i64> {
        self.recent.back().map(|sample| sample.ts)
    }

    /// Returns false for readings that are not newer than what we already have.
    fn push(&mut self, sample: Sample, session_gap_ms: i64) -> bool {
        match self.latest_ts() {
            Some(latest) if sample.ts <= latest => return false,
            Some(latest) if sample.ts - latest > session_gap_ms => *self = Self::new(),
            _ => {}
        }
        self.min = self.min.min(sample.bpm);
        self.max = self.max.max(sample.bpm);
        self.total += u64::from(sample.bpm);
        self.count += 1;
        self.idle = false;
        self.recent.push_back(sample);
        while self.recent.len() > MAX_RECENT
            || self.recent.front().is_some_and(|oldest| sample.ts - oldest.ts > RECENT_MS)
        {
            self.recent.pop_front();
        }
        true
    }

    fn current(&self, smoothing: usize) -> Option<Current> {
        if self.idle {
            return None;
        }
        let window = self.recent.len().min(smoothing.max(1));
        let sum: usize = self.recent.iter().rev().take(window).map(|sample| usize::from(sample.bpm)).sum();
        Some(Current {
            ts: self.latest_ts()?,
            bpm: ((sum + window / 2) / window) as u16,
            min: self.min,
            avg: ((self.total + self.count / 2) / self.count) as u16,
            max: self.max,
            hrv: self.hrv(),
            battery: None,
        })
    }
}

#[derive(Default)]
struct Inner {
    sources: HashMap<i64, Source>,
    /// Devices that are measuring right now.
    paces: HashMap<i64, Pace>,
    batteries: HashMap<i64, Battery>,
    connections: HashMap<i64, usize>,
    active: Option<i64>,
    tuning: Tuning,
}

impl Inner {
    fn current_of(&self, device_id: i64) -> Option<Current> {
        let current = self.sources.get(&device_id)?.current(self.tuning.smoothing)?;
        Some(Current { battery: self.batteries.get(&device_id).map(|battery| battery.percent), ..current })
    }

    fn takes_over(&self, device_id: i64, ts: i64) -> bool {
        let Some(active) = self.active.filter(|active| *active != device_id) else { return true };
        let Some(active_ts) = self.sources.get(&active).and_then(Source::latest_ts) else { return true };
        let lead = ts - active_ts;
        if self.tuning.preferred_device == Some(device_id) {
            return lead > -ACTIVE_GRACE_MS;
        }
        lead > ACTIVE_GRACE_MS
    }
}

pub struct Hub {
    events: broadcast::Sender<Event>,
    inner: Mutex<Inner>,
}

impl Default for Hub {
    fn default() -> Self {
        Self { events: broadcast::channel(256).0, inner: Mutex::default() }
    }
}

impl Hub {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    pub fn send(&self, event: Event) {
        // Fails only when nobody is listening, which is fine.
        let _ = self.events.send(event);
    }

    pub fn tune(&self, tuning: Tuning) {
        self.lock().tuning = tuning;
    }

    /// Record readings, oldest first, and announce the newest one. Late arrivals are ignored.
    pub fn publish(&self, device_id: i64, samples: &[Sample]) {
        self.publish_with_beats(device_id, samples, &[]);
    }

    pub fn publish_with_beats(&self, device_id: i64, samples: &[Sample], beats: &[u16]) {
        let now = crate::now_ms();
        let mut inner = self.lock();
        let session_gap_ms = inner.tuning.session_gap_ms;
        let source = inner.sources.entry(device_id).or_insert_with(Source::new);
        // The clock was set back, for example by a time server. Without a fresh start, everything
        // would look late until the clock has caught up.
        if source.latest_ts().is_some_and(|latest| latest > now + CLOCK_SLACK_MS) {
            *source = Source::new();
        }
        let news = samples.iter().filter(|sample| source.push(**sample, session_gap_ms)).count();
        source.push_beats(now, beats);
        let Some(current) = inner.current_of(device_id).filter(|_| news > 0) else { return };
        if now - current.ts < LIVE_MS {
            // Several readings can arrive at once, which says nothing about the pace.
            let before = inner.paces.get(&device_id);
            let every = before.map_or(1_000, |pace| (now - pace.heard_at).max(pace.every / 2));
            let started = before.is_none();
            inner.paces.insert(device_id, Pace { heard_at: now, every });
            if started {
                self.send(Event::DevicesChanged);
            }
        }

        let active = inner.takes_over(device_id, current.ts);
        if active {
            inner.active = Some(device_id);
        }
        // Sent under the lock so that subscribers see readings in order.
        self.send(Event::Sample { device_id, current, active });
    }

    /// Notice devices that went quiet without saying so. Call this every second or so.
    pub fn look_after_quiet_devices(&self, now: i64) {
        let mut inner = self.lock();
        let before = inner.paces.len();
        inner.paces.retain(|_, pace| !pace.is_quiet(now));
        if inner.paces.len() < before {
            self.send(Event::DevicesChanged);
        }
    }

    pub fn is_measuring(&self, device_id: i64) -> bool {
        self.lock().paces.contains_key(&device_id)
    }

    pub fn set_battery(&self, device_id: i64, battery: Battery) {
        if self.lock().batteries.insert(device_id, battery) != Some(battery) {
            self.send(Event::BatteryChanged { device_id, battery });
            self.send(Event::DevicesChanged);
        }
    }

    pub fn battery(&self, device_id: i64) -> Option<Battery> {
        self.lock().batteries.get(&device_id).copied()
    }

    /// A device stopped measuring. Its session statistics survive a short break.
    pub fn idle(&self, device_id: i64) {
        let mut inner = self.lock();
        if inner.paces.remove(&device_id).is_some() {
            self.send(Event::DevicesChanged);
        }
        match inner.sources.get_mut(&device_id) {
            Some(source) if !source.idle => source.idle = true,
            _ => return,
        }
        let was_active = inner.active == Some(device_id);
        if was_active {
            inner.active = None;
        }
        self.send(Event::Idle { device_id, was_active });
    }

    /// Drop everything known about a device.
    pub fn forget(&self, device_id: i64) {
        self.idle(device_id);
        let mut inner = self.lock();
        inner.sources.remove(&device_id);
        inner.batteries.remove(&device_id);
    }

    /// Latest reading of a device, or of whichever source is active.
    pub fn current(&self, device_id: Option<i64>) -> Option<(i64, Current)> {
        let inner = self.lock();
        let id = device_id.or(inner.active)?;
        Some((id, inner.current_of(id)?))
    }

    /// The last few minutes of a device, or of whichever source is active.
    pub fn recent(&self, device_id: Option<i64>) -> Vec<Sample> {
        let inner = self.lock();
        device_id
            .or(inner.active)
            .and_then(|id| inner.sources.get(&id))
            .map(|source| source.recent.iter().copied().collect())
            .unwrap_or_default()
    }

    pub fn is_online(&self, device_id: i64) -> bool {
        self.lock().connections.contains_key(&device_id)
    }

    /// Everything that is connected right now.
    pub fn online(&self) -> HashSet<i64> {
        self.lock().connections.keys().copied().collect()
    }

    /// Mark a device online until the returned guard is dropped.
    pub fn connect(self: &Arc<Self>, device_id: i64) -> OnlineGuard {
        *self.lock().connections.entry(device_id).or_default() += 1;
        self.send(Event::DevicesChanged);
        OnlineGuard { hub: self.clone(), device_id }
    }
}

pub struct OnlineGuard {
    hub: Arc<Hub>,
    device_id: i64,
}

impl Drop for OnlineGuard {
    fn drop(&mut self) {
        {
            let mut inner = self.hub.lock();
            if let Some(count) = inner.connections.get_mut(&self.device_id) {
                *count -= 1;
                if *count == 0 {
                    inner.connections.remove(&self.device_id);
                }
            }
        }
        self.hub.send(Event::DevicesChanged);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ts: i64) -> [Sample; 1] {
        [Sample { ts, bpm: 80 }]
    }

    fn active(hub: &Hub) -> Option<i64> {
        hub.current(None).map(|(id, _)| id)
    }

    #[test]
    fn the_active_source_is_sticky_until_it_goes_quiet() {
        let hub = Hub::default();
        hub.publish(1, &at(1_000));
        hub.publish(2, &at(1_500));
        assert_eq!(active(&hub), Some(1));
        hub.publish(2, &at(12_000));
        assert_eq!(active(&hub), Some(2));
    }

    #[test]
    fn the_preferred_device_wins_only_while_it_is_recent() {
        let hub = Hub::default();
        hub.tune(Tuning { preferred_device: Some(2), ..Default::default() });
        hub.publish(1, &at(20_000));
        hub.publish(2, &at(1_000));
        assert_eq!(active(&hub), Some(1), "old data from the preferred device stays off air");
        hub.publish(2, &at(19_000));
        assert_eq!(active(&hub), Some(2));
        hub.publish(1, &at(20_500));
        assert_eq!(active(&hub), Some(2));
    }

    #[test]
    fn late_history_never_replaces_a_newer_reading() {
        let hub = Hub::default();
        hub.publish(1, &at(5_000));
        hub.publish(1, &at(4_000));
        assert_eq!(hub.current(Some(1)).unwrap().1.ts, 5_000);
        assert_eq!(hub.recent(Some(1)).len(), 1);
    }

    #[test]
    fn going_idle_frees_the_active_slot_but_keeps_the_session() {
        let hub = Hub::default();
        hub.publish(1, &[Sample { ts: 1_000, bpm: 60 }]);
        hub.idle(1);
        assert_eq!(active(&hub), None);
        hub.publish(1, &[Sample { ts: 2_000, bpm: 100 }]);
        let (_, current) = hub.current(None).unwrap();
        assert_eq!((current.min, current.avg, current.max), (60, 80, 100));
    }

    #[test]
    fn a_long_pause_starts_a_new_session() {
        let hub = Hub::default();
        hub.publish(1, &[Sample { ts: 1_000, bpm: 180 }]);
        hub.publish(1, &[Sample { ts: 1_001 + SESSION_GAP_MS, bpm: 70 }]);
        assert_eq!(hub.current(None).unwrap().1.max, 70);
    }

    #[test]
    fn smoothing_averages_the_last_readings() {
        let hub = Hub::default();
        hub.tune(Tuning { smoothing: 3, ..Default::default() });
        let samples: Vec<Sample> =
            [90, 100, 110, 120].iter().zip(1..).map(|(bpm, ts)| Sample { ts, bpm: *bpm }).collect();
        hub.publish(1, &samples);
        assert_eq!(hub.current(None).unwrap().1.bpm, 110);
    }

    #[test]
    fn a_device_stays_online_while_any_connection_is_open() {
        let hub = Arc::new(Hub::default());
        let first = hub.connect(1);
        let second = hub.connect(1);
        drop(first);
        assert!(hub.is_online(1));
        drop(second);
        assert!(!hub.is_online(1));
    }

    #[test]
    fn a_connected_device_is_not_always_a_measuring_one() {
        let hub = Hub::default();
        let now = crate::now_ms();
        assert!(!hub.is_measuring(1));
        hub.publish(1, &at(now - 600_000));
        assert!(!hub.is_measuring(1), "a late reading is no proof");
        hub.publish(1, &at(now));
        assert!(hub.is_measuring(1));
        hub.look_after_quiet_devices(now + 5_000);
        assert!(hub.is_measuring(1));
        hub.look_after_quiet_devices(now + 10_000);
        assert!(!hub.is_measuring(1));
        hub.publish(1, &at(now + 1));
        hub.idle(1);
        assert!(!hub.is_measuring(1), "it said so itself");
    }

    #[test]
    fn slow_devices_get_more_time_before_they_count_as_quiet() {
        assert!(!Pace { heard_at: 0, every: 30_000 }.is_quiet(60_000));
        assert!(Pace { heard_at: 0, every: 30_000 }.is_quiet(80_000));
        assert!(Pace { heard_at: 0, every: 1_000 }.is_quiet(9_000));
    }

    #[test]
    fn variability_needs_enough_beats_and_ignores_missed_ones() {
        let hub = Hub::default();
        let now = crate::now_ms();
        hub.publish_with_beats(1, &at(now), &[800, 840, 800]);
        assert_eq!(hub.current(Some(1)).unwrap().1.hrv, None);
        let beats: Vec<u16> = (0..30).map(|beat| if beat == 15 { 1700 } else { 800 + (beat % 2) * 40 }).collect();
        hub.publish_with_beats(1, &at(now + 1), &beats);
        let hrv = hub.current(Some(1)).unwrap().1.hrv.unwrap();
        assert!((38..=40).contains(&hrv), "{hrv}");
    }

    #[test]
    fn a_clock_that_was_set_back_does_not_silence_devices() {
        let hub = Hub::default();
        let now = crate::now_ms();
        hub.publish(1, &[Sample { ts: now + 3_600_000, bpm: 80 }]);
        hub.publish(1, &[Sample { ts: now, bpm: 90 }]);
        assert_eq!(hub.current(None).unwrap().1.bpm, 90);
    }
}
