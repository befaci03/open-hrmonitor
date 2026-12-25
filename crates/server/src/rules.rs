//! When automations run. Everything in here is plain logic without any input or output, so that a
//! test can play through an evening of readings in no time.

use std::collections::VecDeque;

use hrm_protocol::{Zones, is_event_name};
use serde::{Deserialize, Serialize};

use crate::hub::Current;

pub const MAX_ACTIONS: usize = 10;
const MAX_TEXT: usize = 4000;
const MAX_HEADERS: usize = 10;
const EVENT_NAME: &str = "Event names can hold up to 32 lowercase letters, digits and dashes.";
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
    /// Heart rate variability in milliseconds.
    HrvAbove {
        ms: u16,
    },
    HrvBelow {
        ms: u16,
    },
    /// Charge of the device in percent.
    BatteryBelow {
        percent: u8,
    },
    /// The heart rate stayed within a few BPM for a while.
    Steady {
        by: u16,
        within_s: u32,
    },
    /// A device is connected, whether it measures or not.
    Connected,

    // These are over right away.
    Exactly {
        bpm: u16,
    },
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
    /// A new lowest one.
    Low,
    ZoneUp,
    ZoneDown,
    /// So much time in this zone or a harder one, once per session.
    ZoneTime {
        from: u8,
        minutes: u32,
    },
    Stopped,
    Disconnected,
    /// Again and again while measuring. Both parts add up.
    Every {
        #[serde(default)]
        minutes: u32,
        #[serde(default)]
        seconds: u32,
    },
    /// Again and again after so many heartbeats.
    Beats {
        count: u32,
    },
    /// Another app says so, through an integration.
    Signal {
        integration_id: i64,
        name: String,
    },
}

impl Trigger {
    /// Whether there is something like "while it lasts".
    pub fn lasts(&self) -> bool {
        matches!(
            self,
            Self::Above { .. }
                | Self::Below { .. }
                | Self::Between { .. }
                | Self::Zone { .. }
                | Self::Measuring
                | Self::HrvAbove { .. }
                | Self::HrvBelow { .. }
                | Self::BatteryBelow { .. }
                | Self::Steady { .. }
                | Self::Connected
        )
    }

    fn validate(&self) -> Result<(), &'static str> {
        let bpm = |value: &u16| (25..=250).contains(value);
        match self {
            Self::Above { bpm: limit } | Self::Below { bpm: limit } | Self::Exactly { bpm: limit } if !bpm(limit) => {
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
            Self::Steady { by, within_s } if !(1..=50).contains(by) || !(5..=600).contains(within_s) => {
                Err("Steady means within 1 to 50 BPM for 5 to 600 seconds.")
            }
            Self::HrvAbove { ms } | Self::HrvBelow { ms } if !(1..=500).contains(ms) => {
                Err("The variability must be between 1 and 500 milliseconds.")
            }
            Self::BatteryBelow { percent } if !(1..=100).contains(percent) => {
                Err("The battery level must be between 1 and 100 percent.")
            }
            Self::ZoneTime { from, minutes } if !(1..=5).contains(from) || !(1..=1440).contains(minutes) => {
                Err("Choose a zone from 1 to 5 and between 1 and 1440 minutes.")
            }
            Self::Every { minutes, seconds }
                if *minutes > 1440 || *seconds > 86_400 || !(1..=86_400).contains(&(minutes * 60 + seconds)) =>
            {
                Err("Choose between one second and one day.")
            }
            Self::Beats { count } if !(1..=1_000_000).contains(count) => {
                Err("Choose between 1 and 1000000 heartbeats.")
            }
            Self::Signal { name, .. } if !is_event_name(name) => Err(EVENT_NAME),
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
    Put,
    Patch,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub name: String,
    pub value: String,
}

/// Things that OBS does without asking for a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObsCommand {
    StartRecord,
    StopRecord,
    PauseRecord,
    ResumeRecord,
    StartReplay,
    StopReplay,
    SaveReplay,
    StartStream,
    StopStream,
    StartCamera,
    StopCamera,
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
        headers: Vec<Header>,
        #[serde(default)]
        body: String,
    },
    /// Post to a channel through a Discord webhook.
    Discord {
        url: String,
        text: String,
        /// Shown instead of the name of the webhook.
        #[serde(default)]
        name: String,
        /// Put it on a card in the color of the effort zone.
        #[serde(default)]
        card: bool,
    },
    /// Show a message on the dashboard.
    Notice {
        text: String,
    },
    /// Do nothing for a moment.
    Wait {
        ms: u32,
    },
    /// Switch another automation on or off.
    Automation {
        automation_id: i64,
        enabled: bool,
    },
    /// Send something to a connected app or Stream Deck.
    Integration {
        integration_id: i64,
        name: String,
        #[serde(default)]
        text: String,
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
    ObsControl {
        command: ObsCommand,
    },
    /// Replace the words of a text source.
    ObsText {
        source: String,
        text: String,
    },
    ObsFilter {
        source: String,
        filter: String,
        enabled: bool,
    },
    ObsMute {
        source: String,
        mute: bool,
    },
}

/// Which of the actions happen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    #[default]
    All,
    /// One of them, picked by chance.
    Random,
    /// One of them, a different one each time.
    Turns,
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
            Self::Web { headers, .. } if headers.len() > MAX_HEADERS => Err("A request can have at most 10 headers."),
            Self::Web { headers, .. } if !headers.iter().all(Header::is_valid) => {
                Err("Header names are made of letters, digits and dashes, and each header fits on one line.")
            }
            Self::Discord { url, .. } if !is_discord_webhook(url) => {
                Err("Paste the link of a Discord webhook. It starts with https://discord.com/api/webhooks/.")
            }
            Self::Discord { text, name, .. } if text.trim().is_empty() || text.len() > 1900 || name.len() > 80 => {
                Err("Discord takes messages of 1 to 1900 characters and names of up to 80.")
            }
            Self::Notice { text } if text.trim().is_empty() || text.len() > 200 => {
                Err("Write a message of up to 200 characters.")
            }
            Self::Wait { ms } if !(100..=300_000).contains(ms) => Err("It can wait for 0.1 to 300 seconds."),
            Self::Widget { event: name, .. } | Self::Integration { name, .. } if !is_event_name(name) => {
                Err(EVENT_NAME)
            }
            Self::Integration { text, .. } | Self::ObsText { text, .. } if text.len() > MAX_TEXT => {
                Err("Links and texts can be at most 4000 characters.")
            }
            Self::ObsText { source, .. } | Self::ObsMute { source, .. } if !named(source) => {
                Err("Enter the name of the OBS source.")
            }
            Self::ObsFilter { source, filter, .. } if !named(source) || !named(filter) => {
                Err("Enter the names of the OBS source and its filter.")
            }
            Self::ObsScene { scene } if !named(scene) => Err("Enter the name of the OBS scene."),
            Self::ObsSource { scene, source, .. } if !named(scene) || !named(source) => {
                Err("Enter the names of the OBS scene and source.")
            }
            _ => Ok(()),
        }
    }
}

impl Header {
    fn is_valid(&self) -> bool {
        let is_token = |byte: u8| byte.is_ascii_alphanumeric() || b"-_".contains(&byte);
        (1..=100).contains(&self.name.len())
            && self.name.bytes().all(is_token)
            && self.value.len() <= 2000
            && !self.value.contains(char::is_control)
    }
}

fn is_discord_webhook(url: &str) -> bool {
    let hosts = ["discord.com", "ptb.discord.com", "canary.discord.com", "discordapp.com"];
    url.len() <= 500
        && url
            .strip_prefix("https://")
            .and_then(|rest| rest.split_once('/'))
            .is_some_and(|(host, path)| hosts.contains(&host) && path.starts_with("api/webhooks/"))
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
    /// Only between these heart rates. Zero stands for no limit.
    #[serde(default)]
    pub only_from: u16,
    #[serde(default)]
    pub only_to: u16,
    /// How likely it runs at all, in percent.
    #[serde(default = "always")]
    pub chance: u8,
    /// How often it may run while someone measures without a break. Zero stands for no limit.
    #[serde(default)]
    pub max_runs: u32,
    #[serde(default)]
    pub order: Order,
    pub then: Vec<Action>,
    /// What to do when it is over. Only for triggers that last.
    #[serde(default)]
    pub afterwards: Vec<Action>,
}

fn always() -> u8 {
    100
}

impl Rule {
    pub fn validate(&self) -> Result<(), &'static str> {
        self.trigger.validate()?;
        if self.only_from > 250 || self.only_to > 250 || (self.only_to > 0 && self.only_from > self.only_to) {
            return Err("The range must go up and stay below 250 BPM.");
        }
        if !(1..=100).contains(&self.chance) || self.max_runs > 1000 {
            return Err("The chance goes from 1 to 100 percent, and the limit up to 1000 runs.");
        }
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
    lowest: u16,
    repeats: i64,
    /// Since this session began.
    runs: u32,
    beats: f64,
    in_zone_ms: i64,
    zone: u8,
}

impl Watcher {
    /// Start in the middle of things: someone who sets up "when I start measuring" while measuring does
    /// not mean right now.
    pub fn joining(rule: &Rule, now: i64, already: Option<(i64, Current)>, connected: bool) -> Self {
        let mut watcher = Self::default();
        if let Some((device_id, current)) = already.filter(|(_, current)| now - current.ts < OFFLINE_AFTER_MS) {
            watcher.saw(now, device_id, current);
            watcher.active = rule.trigger == Trigger::Measuring;
        }
        watcher.active |= connected && rule.trigger == Trigger::Connected;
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
            self.lowest = current.min;
        }
        if self.online_since.is_none() {
            self.online_since = Some(now);
            (self.repeats, self.runs, self.beats, self.in_zone_ms, self.zone) = (0, 0, 0.0, 0, 0);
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
        // Lost readings count for a while, but not for an hour.
        let passed = self.recent.back().map_or(0, |(at, _)| (now - at).clamp(0, 15_000));
        self.saw(now, device_id, current);
        let is_record = current.max > std::mem::replace(&mut self.best, current.max);
        let is_low = current.min < std::mem::replace(&mut self.lowest, current.min);
        let settled = self.online_since.is_some_and(|since| now - since >= RECORD_QUIET_MS);

        let (up, down) = (zones.zone(current.bpm), zones.zone(current.bpm + MARGIN));
        let before = if self.zone == 0 { up } else { self.zone };
        self.zone = if up > before { up } else { down.min(before) };

        let happened = match rule.trigger {
            Trigger::Record => is_record && settled,
            Trigger::Low => is_low && settled,
            Trigger::ZoneUp => self.zone > before,
            Trigger::ZoneDown => self.zone < before,
            Trigger::Exactly { bpm } => {
                let mut latest = self.recent.iter().rev().map(|(_, bpm)| *bpm);
                latest.next() == Some(bpm) && latest.next() != Some(bpm)
            }
            Trigger::Beats { count } => {
                let already = (self.beats / f64::from(count)).floor();
                self.beats += f64::from(current.bpm) * passed as f64 / 60_000.0;
                (self.beats / f64::from(count)).floor() > already
            }
            Trigger::ZoneTime { from, minutes } if up >= from => {
                let goal = i64::from(minutes) * 60_000;
                let already = self.in_zone_ms;
                self.in_zone_ms += passed;
                already < goal && self.in_zone_ms >= goal
            }
            _ => return self.check(rule, zones, now),
        };
        if happened { self.run_once(rule, now) } else { None }
    }

    /// Something happened that has nothing to do with readings: a signal, or a device that came or went.
    pub fn happened(&mut self, rule: &Rule, now: i64) -> Option<Moment> {
        if self.active {
            return None;
        }
        let run = self.run_once(rule, now);
        self.active = run.is_some() && rule.trigger.lasts();
        run
    }

    /// The device said that it stopped.
    pub fn idle(&mut self, rule: &Rule, now: i64) -> Option<Moment> {
        self.online_since.take()?;
        self.recent.clear();
        self.since = None;
        match rule.trigger {
            Trigger::Stopped => return self.run_once(rule, now),
            // Still there, just not measuring.
            Trigger::Connected => return None,
            _ => {}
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
        let Current { bpm, hrv, battery, .. } = self.latest?;
        let online_since = self.online_since?;
        let margin = if self.active { MARGIN } else { 0 };
        let (lowest, highest) = (bpm.saturating_sub(margin), bpm + margin);
        let holds = match rule.trigger {
            Trigger::Above { bpm: limit } => highest > limit,
            Trigger::Below { bpm: limit } => lowest < limit,
            Trigger::Between { low, high } => highest >= low && lowest <= high,
            Trigger::Zone { from, to } => zones.zone(highest) >= from && zones.zone(lowest) <= to,
            Trigger::Measuring => true,
            Trigger::HrvAbove { ms } => hrv.is_some_and(|hrv| hrv + margin > ms),
            Trigger::HrvBelow { ms } => hrv.is_some_and(|hrv| hrv.saturating_sub(margin) < ms),
            Trigger::BatteryBelow { percent } => battery.is_some_and(|battery| battery < percent),
            Trigger::Steady { by, within_s } => {
                let from = now - i64::from(within_s) * 1000;
                let window = || self.recent.iter().filter(|(at, _)| *at >= from).map(|(_, bpm)| *bpm);
                let spread = window().max().unwrap_or(0) - window().min().unwrap_or(0);
                online_since <= from && spread <= by + margin
            }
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
            Trigger::Every { minutes, seconds } => {
                let period = i64::from(minutes) * 60_000 + i64::from(seconds) * 1000;
                let repeats = (now - online_since) / period.max(1000);
                let due = repeats > self.repeats;
                self.repeats = repeats;
                return if due { self.run_once(rule, now) } else { None };
            }
            _ => return None,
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
        let bpm = self.latest.map(|current| current.bpm).filter(|_| self.online_since.is_some());
        let wanted = bpm.is_none_or(|bpm| bpm >= rule.only_from && (rule.only_to == 0 || bpm <= rule.only_to));
        let allowed = rule.max_runs == 0 || self.runs < rule.max_runs;
        (wanted && allowed && self.has_rested(rule, now)).then(|| {
            self.last_run = Some(now);
            self.runs += 1;
            Moment::Then
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(trigger: Trigger) -> Rule {
        Rule {
            trigger,
            for_s: 0,
            cooldown_s: 0,
            only_from: 0,
            only_to: 0,
            chance: 100,
            max_runs: 0,
            order: Order::All,
            then: Vec::new(),
            afterwards: Vec::new(),
        }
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
        let every = rule(Trigger::Every { minutes: 1, seconds: 0 });
        assert_eq!(play(&every, std::iter::repeat_n(90, 130)), [(60, Then), (120, Then)]);
        let every = rule(Trigger::Every { minutes: 0, seconds: 3 });
        assert_eq!(play(&every, std::iter::repeat_n(90, 8)), [(3, Then), (6, Then)]);
        let old: Trigger = serde_json::from_str(r#"{ "type": "every", "minutes": 15 }"#).unwrap();
        assert_eq!(old, Trigger::Every { minutes: 15, seconds: 0 });
    }

    #[test]
    fn zones_are_crossed_and_time_in_them_adds_up() {
        // Zone 4 starts at 152 and zone 5 at 171.
        let beats = [140, 153, 151, 149, 148, 153, 172, 100];
        assert_eq!(play(&rule(Trigger::ZoneUp), beats), [(1, Then), (5, Then), (6, Then)]);
        assert_eq!(play(&rule(Trigger::ZoneDown), beats), [(4, Then), (7, Then)]);
        let effort =
            std::iter::repeat_n(155, 40).chain(std::iter::repeat_n(90, 40)).chain(std::iter::repeat_n(155, 90));
        assert_eq!(play(&rule(Trigger::ZoneTime { from: 4, minutes: 1 }), effort), [(100, Then)]);
    }

    #[test]
    fn beats_exact_values_and_steadiness() {
        assert_eq!(play(&rule(Trigger::Beats { count: 10 }), std::iter::repeat_n(120, 12)), [(5, Then), (10, Then)]);
        assert_eq!(play(&rule(Trigger::Exactly { bpm: 100 }), [99, 100, 100, 101, 100]), [(1, Then), (4, Then)]);
        let calm = std::iter::repeat_n(80, 7).chain([82, 84, 95]);
        assert_eq!(play(&rule(Trigger::Steady { by: 3, within_s: 5 }), calm), [(5, Then), (9, Afterwards)]);
    }

    #[test]
    fn limits_on_top_of_a_trigger() {
        let every = Rule { only_from: 100, max_runs: 2, ..rule(Trigger::Every { minutes: 0, seconds: 1 }) };
        assert_eq!(play(&every, [90, 90, 100, 90, 120, 120, 120]), [(2, Then), (4, Then)]);
    }

    #[test]
    fn a_connected_device_does_not_have_to_measure() {
        let rule = rule(Trigger::Connected);
        let mut watcher = Watcher::joining(&rule, 0, None, false);
        assert_eq!(watcher.happened(&rule, 1000), Some(Then));
        assert_eq!(watcher.happened(&rule, 2000), None);
        assert_eq!(watcher.idle(&rule, 3000), None);
        assert_eq!(watcher.end(), Some(Afterwards));
        assert!(Watcher::joining(&rule, 0, None, true).is_active());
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
        let mut watcher = Watcher::joining(&rule, 1000, Some((1, current)), true);
        assert_eq!(watcher.tick(&rule, &Zones::default(), 2000), None);
        assert_eq!(watcher.idle(&rule, 3000), Some(Afterwards));
    }

    #[test]
    fn nonsense_is_refused() {
        let web =
            |url: &str| Action::Web { method: Method::Get, url: url.into(), headers: Vec::new(), body: String::new() };
        for (name, value) in [("X y", "1"), ("X-Y", "1\r\nEvil: 1"), ("", "1")] {
            assert!(!Header { name: name.into(), value: value.into() }.is_valid());
        }
        let action = web("https://example.com");
        let good = Rule { then: vec![action.clone()], ..rule(Trigger::Above { bpm: 150 }) };
        assert!(good.validate().is_ok());
        let bad_triggers = [
            Trigger::Above { bpm: 0 },
            Trigger::Between { low: 120, high: 100 },
            Trigger::Zone { from: 0, to: 9 },
            Trigger::Rise { by: 0, within_s: 5 },
            Trigger::Every { minutes: 0, seconds: 0 },
            Trigger::Every { minutes: u32::MAX, seconds: 1 },
            Trigger::Beats { count: 0 },
            Trigger::Signal { integration_id: 1, name: "No spaces".into() },
        ];
        for trigger in bad_triggers {
            assert!(Rule { trigger, ..good.clone() }.validate().is_err());
        }
        let bad_actions = [
            web("file:///etc/passwd"),
            Action::Discord {
                url: "https://discord.com.evil.example/api/webhooks/1".into(),
                text: "hi".into(),
                name: String::new(),
                card: false,
            },
            Action::Wait { ms: 0 },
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
