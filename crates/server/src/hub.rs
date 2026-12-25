//! Keeps track of what every source is measuring and fans it out to dashboards and widgets.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use hrm_protocol::Sample;
use tokio::sync::broadcast;

use crate::auth::TokenHash;

/// How long the active source keeps its spot after going quiet. Without this, wearing a watch
/// and a band at once would make widgets flicker between the two.
const ACTIVE_GRACE_MS: i64 = 10_000;
/// A pause this long starts a new session, with fresh minimum, average and maximum.
const SESSION_GAP_MS: i64 = 5 * 60_000;
const RECENT_MS: i64 = 5 * 60_000;
/// Readings are never from the future, unless the clock moved.
const CLOCK_SLACK_MS: i64 = 2_000;
/// Bounds memory if a device floods us with readings.
const MAX_RECENT: usize = 1200;

/// What to put on screen for a source right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Current {
    pub ts: i64,
    pub bpm: u16,
    pub min: u16,
    pub avg: u16,
    pub max: u16,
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
    DeviceRevoked(i64),
    WidgetChanged(i64),
    /// Another app called the trigger link of a widget.
    Triggered {
        widget_id: i64,
        name: Arc<str>,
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
}

impl Default for Tuning {
    fn default() -> Self {
        Self { smoothing: 1, preferred_device: None }
    }
}

struct Source {
    recent: VecDeque<Sample>,
    min: u16,
    max: u16,
    total: u64,
    count: u64,
    idle: bool,
}

impl Source {
    fn new() -> Self {
        Self { recent: VecDeque::new(), min: u16::MAX, max: 0, total: 0, count: 0, idle: true }
    }

    fn latest_ts(&self) -> Option<i64> {
        self.recent.back().map(|sample| sample.ts)
    }

    /// Returns false for readings that are not newer than what we already have.
    fn push(&mut self, sample: Sample) -> bool {
        match self.latest_ts() {
            Some(latest) if sample.ts <= latest => return false,
            Some(latest) if sample.ts - latest > SESSION_GAP_MS => *self = Self::new(),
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
        })
    }
}

#[derive(Default)]
struct Inner {
    sources: HashMap<i64, Source>,
    connections: HashMap<i64, usize>,
    active: Option<i64>,
    tuning: Tuning,
}

impl Inner {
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
        let mut inner = self.lock();
        let smoothing = inner.tuning.smoothing;
        let source = inner.sources.entry(device_id).or_insert_with(Source::new);
        // The clock was set back, for example by a time server. Without a fresh start, everything
        // would look late until the clock has caught up.
        if source.latest_ts().is_some_and(|latest| latest > crate::now_ms() + CLOCK_SLACK_MS) {
            *source = Source::new();
        }
        let news = samples.iter().filter(|sample| source.push(**sample)).count();
        let Some(current) = source.current(smoothing).filter(|_| news > 0) else { return };

        let active = inner.takes_over(device_id, current.ts);
        if active {
            inner.active = Some(device_id);
        }
        // Sent under the lock so that subscribers see readings in order.
        self.send(Event::Sample { device_id, current, active });
    }

    /// A device stopped measuring. Its session statistics survive a short break.
    pub fn idle(&self, device_id: i64) {
        let mut inner = self.lock();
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
        self.lock().sources.remove(&device_id);
    }

    /// Latest reading of a device, or of whichever source is active.
    pub fn current(&self, device_id: Option<i64>) -> Option<(i64, Current)> {
        let inner = self.lock();
        let id = device_id.or(inner.active)?;
        Some((id, inner.sources.get(&id)?.current(inner.tuning.smoothing)?))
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
    fn a_clock_that_was_set_back_does_not_silence_devices() {
        let hub = Hub::default();
        let now = crate::now_ms();
        hub.publish(1, &[Sample { ts: now + 3_600_000, bpm: 80 }]);
        hub.publish(1, &[Sample { ts: now, bpm: 90 }]);
        assert_eq!(hub.current(None).unwrap().1.bpm, 90);
    }
}
