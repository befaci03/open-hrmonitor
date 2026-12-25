//! When automations run. Everything in here is plain logic without any input or output, so that a
//! test can play through an evening of readings in no time.

use std::collections::VecDeque;

use hrm_protocol::{Zones, is_event_name};
use serde::{Deserialize, Serialize};

use crate::hub::Current;

pub const MAX_ACTIONS: usize = 10;
const MAX_TEXT: usize = 4000;
/// Without readings for this long, nobody is measuring. Watches can be set to send every 10 seconds, so
/// this leaves room for a few that got lost.
pub const OFFLINE_AFTER_MS: i64 = 60_000;
/// What started at 150 BPM only ends below 147. Without this, a heart rate right at the limit would
/// switch the lights on and off with every beat.
const MARGIN: u16 = 3;
/// At the start of a session nearly every reading is a record.
const RECORD_QUIET_MS: i64 = 60_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Trigger {
    // These last for a while, so something can happen when they end as well.
    Above {
        bpm: u16,
    },
    Below {
        bpm: u16,
    },
    /// Both ends included.
    Between {
        low: u16,
        high: u16,
    },
    /// Both ends included.
    Zone {
        from: u8,
        to: u8,
    },
    Measuring,

    // These are over right away.
    Rise {
        by: u16,
        within_s: u32,
    },
    Fall {
        by: u16,
        within_s: u32,
    },
    /// A new highest heart rate of the session.
    Record,
    Stopped,
    /// Again and again while measuring.
    Every {
        minutes: u32,
    },
}

impl Trigger {
    /// Whether there is something like "while it lasts".
    pub fn lasts(&self) -> bool {
        matches!(
            self,
            Self::Above { .. } | Self::Below { .. } | Self::Between { .. } | Self::Zone { .. } | Self::Measuring
        )
    }

    fn validate(&self) -> Result<(), &'static str> {
        let bpm = |value: &u16| (25..=250).contains(value);
        match self {
            Self::Above { bpm: limit } | Self::Below { bpm: limit } if !bpm(limit) => {
                Err("The heart rate must be between 25 and 250 BPM.")
            }
            Self::Between { low, high } if !bpm(low) || !bpm(high) || low > high => {
                Err("The range must go up and stay between 25 and 250 BPM.")
            }
            Self::Zone { from, to } if !(1..=5).contains(from) || !(1..=5).contains(to) || from > to => {
                Err("Zones go from 1 to 5, and the first one must not be higher than the last.")
            }
            Self::Rise { by, within_s } | Self::Fall { by, within_s }
                if !(5..=200).contains(by) || !(2..=600).contains(within_s) =>
            {
                Err("A jump must be 5 to 200 BPM within 2 to 600 seconds.")
            }
            Self::Every { minutes } if !(1..=1440).contains(minutes) => Err("Choose between 1 and 1440 minutes."),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    #[default]
    Get,
    Post,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// Open a web address. Address and body may contain placeholders such as `{bpm}`.
    Web {
        #[serde(default)]
        method: Method,
        url: String,
        #[serde(default)]
        body: String,
    },
    /// Play the animations of a widget that wait for this event.
    Widget {
        widget_id: i64,
        event: String,
    },
    ObsScene {
        scene: String,
    },
    ObsSource {
        scene: String,
        source: String,
        show: bool,
    },
}

impl Action {
    fn validate(&self) -> Result<(), &'static str> {
        let named = |name: &String| !name.trim().is_empty() && name.len() <= 500;
        match self {
            Self::Web { url, .. } if !(url.starts_with("http://") || url.starts_with("https://")) => {
                Err("Links must start with http:// or https://.")
            }
            Self::Web { url, body, .. } if url.len() > MAX_TEXT || body.len() > MAX_TEXT => {
                Err("Links and texts can be at most 4000 characters.")
            }
            Self::Widget { event, .. } if !is_event_name(event) => {
                Err("Event names can hold up to 32 lowercase letters, digits and dashes.")
            }
            Self::ObsScene { scene } if !named(scene) => Err("Enter the name of the OBS scene."),
            Self::ObsSource { scene, source, .. } if !named(scene) || !named(source) => {
                Err("Enter the names of the OBS scene and source.")
            }
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub trigger: Trigger,
    /// How long it has to hold before anything happens. Only for triggers that last.
    #[serde(default)]
    pub for_s: u32,
    /// Shortest time between two runs.
    #[serde(default)]
    pub cooldown_s: u32,
    pub then: Vec<Action>,
    /// What to do when it is over. Only for triggers that last.
    #[serde(default)]
    pub afterwards: Vec<Action>,
}

impl Rule {
    pub fn validate(&self) -> Result<(), &'static str> {
        self.trigger.validate()?;
        if self.for_s > 3600 || self.cooldown_s > 86_400 {
            return Err("It can wait for up to an hour, and pause for up to a day.");
        }
        validate_actions(&self.then)?;
        validate_actions(&self.afterwards)?;
        if self.then.is_empty() && self.afterwards.is_empty() {
            return Err("Add something to do.");
        }
        Ok(())
    }

    /// Whether progress made under `other` still means the same.
    pub fn waits_like(&self, other: &Self) -> bool {
        self.trigger == other.trigger && self.for_s == other.for_s
    }
}

pub fn validate_actions(actions: &[Action]) -> Result<(), &'static str> {
    if actions.len() > MAX_ACTIONS {
        return Err("An automation can do at most 10 things at once.");
    }
    actions.iter().try_for_each(Action::validate)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    Then,
    Afterwards,
}

/// Follows the heart rate on behalf of one rule.
#[derive(Debug, Default)]
pub struct Watcher {
    device_id: Option<i64>,
    latest: Option<Current>,
    /// Time of arrival and heart rate, for jumps.
    recent: VecDeque<(i64, u16)>,
    online_since: Option<i64>,
    /// Since when the condition holds.
    since: Option<i64>,
    active: bool,
    last_run: Option<i64>,
    best: u16,
    repeats: i64,
}

impl Watcher {
    /// Start in the middle of things: someone who sets up "when I start measuring" while measuring does
    /// not mean right now.
    pub fn joining(rule: &Rule, now: i64, already: Option<(i64, Current)>) -> Self {
        let mut watcher = Self::default();
        if let Some((device_id, current)) = already.filter(|(_, current)| now - current.ts < OFFLINE_AFTER_MS) {
            watcher.saw(now, device_id, current);
            watcher.active = rule.trigger == Trigger::Measuring;
        }
        watcher
    }

    /// Leave early, because the rule itself went away.
    pub fn end(&mut self) -> Option<Moment> {
        std::mem::take(&mut self.active).then_some(Moment::Afterwards)
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The latest reading, also shortly after it ended.
    pub fn latest(&self) -> Option<Current> {
        self.latest
    }

    fn saw(&mut self, now: i64, device_id: i64, current: Current) {
        if self.device_id != Some(device_id) {
            // Two sensors rarely agree, and that is neither a jump nor a record.
            self.device_id = Some(device_id);
            self.recent.clear();
            self.best = current.max;
        }
        if self.online_since.is_none() {
            self.online_since = Some(now);
            self.repeats = 0;
        }
        self.recent.push_back((now, current.bpm));
        while self.recent.front().is_some_and(|(at, _)| now - at > 600_000) || self.recent.len() > 3000 {
            self.recent.pop_front();
        }
        self.latest = Some(current);
    }

    pub fn reading(
        &mut self,
        rule: &Rule,
        zones: &Zones,
        now: i64,
        device_id: i64,
        current: Current,
    ) -> Option<Moment> {
        // Bands that sync late tell about the past. Too late to do something about it.
        if now - current.ts > OFFLINE_AFTER_MS {
            return None;
        }
        self.saw(now, device_id, current);
        let is_record = current.max > std::mem::replace(&mut self.best, current.max);
        let settled = self.online_since.is_some_and(|since| now - since >= RECORD_QUIET_MS);
        if rule.trigger == Trigger::Record && is_record && settled {
            return self.run_once(rule, now);
        }
        self.check(rule, zones, now)
    }

    /// The device said that it stopped.
    pub fn idle(&mut self, rule: &Rule, now: i64) -> Option<Moment> {
        self.online_since.take()?;
        self.recent.clear();
        self.since = None;
        if rule.trigger == Trigger::Stopped {
            return self.run_once(rule, now);
        }
        std::mem::take(&mut self.active).then_some(Moment::Afterwards)
    }

    /// Call this now and then, because time passes also without readings.
    pub fn tick(&mut self, rule: &Rule, zones: &Zones, now: i64) -> Option<Moment> {
        self.online_since?;
        if self.recent.back().is_none_or(|(at, _)| now - at > OFFLINE_AFTER_MS) {
            return self.idle(rule, now);
        }
        self.check(rule, zones, now)
    }

    fn check(&mut self, rule: &Rule, zones: &Zones, now: i64) -> Option<Moment> {
        let bpm = self.latest?.bpm;
        let online_since = self.online_since?;
        let margin = if self.active { MARGIN } else { 0 };
        let (lowest, highest) = (bpm.saturating_sub(margin), bpm + margin);
        let holds = match rule.trigger {
            Trigger::Above { bpm: limit } => highest > limit,
            Trigger::Below { bpm: limit } => lowest < limit,
            Trigger::Between { low, high } => highest >= low && lowest <= high,
            Trigger::Zone { from, to } => zones.zone(highest) >= from && zones.zone(lowest) <= to,
            Trigger::Measuring => true,
            Trigger::Rise { by, within_s } | Trigger::Fall { by, within_s } => {
                let window = self.recent.iter().filter(|(at, _)| now - at <= i64::from(within_s) * 1000);
                let jump = window.map(|(_, before)| match rule.trigger {
                    Trigger::Rise { .. } => bpm.saturating_sub(*before),
                    _ => before.saturating_sub(bpm),
                });
                if jump.max().is_some_and(|jump| jump >= by) && self.has_rested(rule, now) {
                    // The next jump starts from here.
                    self.recent.drain(..self.recent.len() - 1);
                    return self.run_once(rule, now);
                }
                return None;
            }
            Trigger::Every { minutes } => {
                let repeats = (now - online_since) / (i64::from(minutes) * 60_000);
                let due = repeats > self.repeats;
                self.repeats = repeats;
                return if due { self.run_once(rule, now) } else { None };
            }
            Trigger::Record | Trigger::Stopped => return None,
        };

        if !holds {
            self.since = None;
            return std::mem::take(&mut self.active).then_some(Moment::Afterwards);
        }
        let since = *self.since.get_or_insert(now);
        if self.active || now - since < i64::from(rule.for_s) * 1000 {
            return None;
        }
        let run = self.run_once(rule, now);
        self.active = run.is_some();
        run
    }

    fn has_rested(&self, rule: &Rule, now: i64) -> bool {
        self.last_run.is_none_or(|last| now - last >= i64::from(rule.cooldown_s) * 1000)
    }

    fn run_once(&mut self, rule: &Rule, now: i64) -> Option<Moment> {
        self.has_rested(rule, now).then(|| {
            self.last_run = Some(now);
            Moment::Then
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(trigger: Trigger) -> Rule {
        Rule { trigger, for_s: 0, cooldown_s: 0, then: Vec::new(), afterwards: Vec::new() }
    }

    /// Play one heart rate per second and note when something happened.
    fn play(rule: &Rule, beats: impl IntoIterator<Item = u16>) -> Vec<(i64, Moment)> {
        let mut watcher = Watcher::default();
        let mut max = 0;
        let mut log = Vec::new();
        for (second, bpm) in beats.into_iter().enumerate() {
            let second = second as i64;
            let now = 1_000_000 + second * 1000;
            // Zero stands for silence.
            let moment = if bpm == 0 {
                watcher.tick(rule, &Zones::default(), now)
            } else {
                max = max.max(bpm);
                watcher.reading(
                    rule,
                    &Zones::default(),
                    now,
                    1,
                    Current { ts: now, bpm, min: 60, avg: 80, max, ..Default::default() },
                )
            };
            log.extend(moment.map(|moment| (second, moment)));
        }
        log
    }

    use Moment::{Afterwards, Then};

    #[test]
    fn above_runs_once_and_ends_with_some_margin() {
        let rule = rule(Trigger::Above { bpm: 150 });
        assert_eq!(play(&rule, [150, 151, 160, 149, 148, 147, 140, 152]), [(1, Then), (5, Afterwards), (7, Then)]);
    }

    #[test]
    fn below_between_and_zones() {
        assert_eq!(
            play(&rule(Trigger::Below { bpm: 60 }), [60, 59, 62, 63, 64]),
            [(1, Then), (3, Afterwards)],
            "below 60 ends at 63"
        );
        assert_eq!(
            play(&rule(Trigger::Between { low: 100, high: 110 }), [99, 100, 113, 114, 110, 97, 96]),
            [(1, Then), (3, Afterwards), (4, Then), (6, Afterwards)]
        );
        // With a maximum of 190, zone 4 starts at 152 and zone 5 at 171.
        assert_eq!(
            play(&rule(Trigger::Zone { from: 4, to: 4 }), [151, 152, 149, 148, 172, 170]),
            [(1, Then), (3, Afterwards), (5, Then)]
        );
    }

    #[test]
    fn it_has_to_hold_for_a_while() {
        let rule = Rule { for_s: 3, ..rule(Trigger::Above { bpm: 100 }) };
        assert_eq!(play(&rule, [110, 110, 90, 110, 110, 110, 110, 90]), [(6, Then), (7, Afterwards)]);
    }

    #[test]
    fn a_pause_delays_the_next_run_and_nothing_ends_that_never_began() {
        let rule = Rule { cooldown_s: 5, ..rule(Trigger::Above { bpm: 100 }) };
        assert_eq!(play(&rule, [110, 90, 110, 90, 110, 110, 110]), [(0, Then), (1, Afterwards), (5, Then)]);
    }

    #[test]
    fn silence_ends_what_was_going_on() {
        let beats = |silence| [110].into_iter().chain(std::iter::repeat_n(0, silence)).chain([110]);
        let above = rule(Trigger::Above { bpm: 100 });
        assert_eq!(play(&above, beats(59)), [(0, Then)], "a few lost readings do not matter");
        assert_eq!(play(&above, beats(70)), [(0, Then), (61, Afterwards), (71, Then)]);
        assert_eq!(play(&rule(Trigger::Stopped), beats(70)), [(61, Then)]);
        assert_eq!(play(&rule(Trigger::Measuring), beats(70)), [(0, Then), (61, Afterwards), (71, Then)]);
    }

    #[test]
    fn jumps_count_once() {
        let rise = rule(Trigger::Rise { by: 20, within_s: 5 });
        assert_eq!(play(&rise, [80, 85, 101, 105, 110, 122]), [(2, Then), (5, Then)]);
        assert_eq!(play(&rise, (0..60).map(|second| 80 + second)), [], "slowly does not count");
        assert_eq!(play(&rule(Trigger::Fall { by: 20, within_s: 5 }), [120, 125, 104, 100]), [(2, Then)]);
    }

    #[test]
    fn records_stay_quiet_in_the_first_minute() {
        let beats = (0..60).map(|second| 80 + second).chain([140, 139, 141, 141]);
        assert_eq!(play(&rule(Trigger::Record), beats), [(60, Then), (62, Then)]);
    }

    #[test]
    fn every_few_minutes_while_measuring() {
        let every = rule(Trigger::Every { minutes: 1 });
        assert_eq!(play(&every, std::iter::repeat_n(90, 130)), [(60, Then), (120, Then)]);
    }

    #[test]
    fn another_device_is_neither_a_jump_nor_a_record() {
        let zones = Zones::default();
        let at = |now, bpm| Current { ts: now, bpm, min: bpm, avg: bpm, max: bpm, ..Default::default() };
        for trigger in [Trigger::Rise { by: 20, within_s: 60 }, Trigger::Record] {
            let rule = rule(trigger);
            let mut watcher = Watcher::default();
            for now in (0..70_000).step_by(1000) {
                assert_eq!(watcher.reading(&rule, &zones, now, 1, at(now, 80)), None);
            }
            assert_eq!(watcher.reading(&rule, &zones, 70_000, 2, at(70_000, 130)), None);
        }
    }

    #[test]
    fn readings_from_the_past_are_ignored() {
        let rule = rule(Trigger::Above { bpm: 100 });
        let old = Current { ts: 0, bpm: 180, min: 180, avg: 180, max: 180, ..Default::default() };
        assert_eq!(Watcher::default().reading(&rule, &Zones::default(), 600_000, 1, old), None);
    }

    #[test]
    fn setting_up_the_start_while_measuring_waits_for_the_next_one() {
        let rule = rule(Trigger::Measuring);
        let current = Current { ts: 1000, bpm: 80, min: 80, avg: 80, max: 80, ..Default::default() };
        let mut watcher = Watcher::joining(&rule, 1000, Some((1, current)));
        assert_eq!(watcher.tick(&rule, &Zones::default(), 2000), None);
        assert_eq!(watcher.idle(&rule, 3000), Some(Afterwards));
    }

    #[test]
    fn nonsense_is_refused() {
        let action = Action::Web { method: Method::Get, url: "https://example.com".into(), body: String::new() };
        let good = Rule { then: vec![action.clone()], ..rule(Trigger::Above { bpm: 150 }) };
        assert!(good.validate().is_ok());
        let bad_triggers = [
            Trigger::Above { bpm: 0 },
            Trigger::Between { low: 120, high: 100 },
            Trigger::Zone { from: 0, to: 9 },
            Trigger::Rise { by: 0, within_s: 5 },
            Trigger::Every { minutes: 0 },
        ];
        for trigger in bad_triggers {
            assert!(Rule { trigger, ..good.clone() }.validate().is_err());
        }
        let bad_actions = [
            Action::Web { method: Method::Get, url: "file:///etc/passwd".into(), body: String::new() },
            Action::Widget { widget_id: 1, event: "No spaces".into() },
            Action::ObsScene { scene: " ".into() },
        ];
        for bad in bad_actions {
            assert!(Rule { then: vec![bad], ..good.clone() }.validate().is_err());
        }
        assert!(Rule { then: vec![action; MAX_ACTIONS + 1], ..good.clone() }.validate().is_err());
        assert!(Rule { then: Vec::new(), ..good }.validate().is_err());
    }
}
