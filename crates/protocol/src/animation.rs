//! How elements move.
//!
//! An animation is an effect (what moves) with a timing (how fast, and when). The movements of
//! the built-in effects live in `web/assets/effects.json`, which the web page and the OpenDeck
//! plugin share.

use serde::{Deserialize, Serialize};

pub const MAX_ANIMATIONS: usize = 4;
pub const MAX_STAGES: usize = 10;
pub const MAX_FRAMES: usize = 20;
const DURATIONS_MS: std::ops::RangeInclusive<u32> = 100..=60_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    #[default]
    Beat,
    Pulse,
    Wave,
    Bounce,
    Float,
    Swing,
    Shake,
    Spin,
    Blink,
    Pop,
    Thump,
    Jelly,
    Breathe,
    Jump,
    Hover,
    Drift,
    Orbit,
    Wobble,
    Nod,
    Tada,
    Flip,
    Coin,
    Roll,
    Stretch,
    Glitch,
    Glow,
    Flash,
    Rainbow,
    Focus,
    FadeIn,
    Rise,
    DropIn,
    ZoomIn,
    SlideIn,
    SpinIn,
    Stamp,
    /// Moves along [`Animation::frames`].
    Custom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Timing {
    /// One cycle per heartbeat.
    #[default]
    Heart,
    /// The cycle length changes whenever the heart rate reaches one of [`Animation::stages`].
    Stages,
    /// Always [`Animation::duration_ms`].
    Fixed,
    /// Plays when another app calls the trigger link with the name in [`Animation::event`].
    Event,
    /// Plays once when the element shows up.
    Appear,
    /// Plays whenever the heart rate is another number than before.
    Change,
    /// Plays whenever the heart enters another effort zone.
    Zone,
}

/// How to get from one step to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Easing {
    /// Whatever suits the effect.
    #[default]
    Auto,
    Smooth,
    Linear,
    /// Goes a little too far and swings back.
    Springy,
    /// Waits, then jumps.
    Jumpy,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Animation {
    pub effect: Effect,
    pub timing: Timing,
    /// Length of one cycle. With stages, this applies below the first one.
    pub duration_ms: u32,
    /// How many heartbeats one cycle takes. Only for [`Timing::Heart`].
    pub beats: u8,
    /// Start this much later, so that several elements can take turns.
    pub delay_ms: u32,
    pub easing: Easing,
    /// Play it backwards.
    pub reverse: bool,
    /// Rest while the heart rate is not between these two. Zero means no limit.
    pub only_from: u16,
    pub only_to: u16,
    /// Percent by which movements are exaggerated or toned down.
    pub strength: u16,
    /// Move more the closer the heart rate gets to its maximum.
    pub intensify: bool,
    pub stages: Vec<Stage>,
    pub event: String,
    /// Cycles to play per event.
    pub repeat: u8,
    /// Keep the element out of sight while no event is playing.
    pub only_during_event: bool,
    pub frames: Vec<Frame>,
    /// Move at constant speed between custom frames instead of easing in and out.
    pub linear: bool,
}

/// From this heart rate on, a cycle takes this long.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stage {
    pub from: u16,
    pub duration_ms: u32,
}

/// Where a custom animation is at some point of its cycle.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Frame {
    /// Percent of the cycle.
    pub at: f32,
    /// Percent.
    pub scale: f32,
    /// Offsets in percent of the element's own size.
    pub x: f32,
    pub y: f32,
    /// Degrees.
    pub rotate: f32,
    pub skew: f32,
    /// Percent.
    pub opacity: f32,
    /// Percent, on top of `scale`. Negative values mirror.
    pub scale_x: f32,
    pub scale_y: f32,
    /// Pixels.
    pub blur: f32,
    /// Shift of all colors in degrees.
    pub hue: f32,
    /// Percent.
    pub brightness: f32,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            at: 0.0,
            scale: 100.0,
            x: 0.0,
            y: 0.0,
            rotate: 0.0,
            skew: 0.0,
            opacity: 100.0,
            scale_x: 100.0,
            scale_y: 100.0,
            blur: 0.0,
            hue: 0.0,
            brightness: 100.0,
        }
    }
}

impl Default for Animation {
    fn default() -> Self {
        Self {
            effect: Effect::default(),
            timing: Timing::default(),
            duration_ms: 1000,
            beats: 1,
            delay_ms: 0,
            easing: Easing::default(),
            reverse: false,
            only_from: 0,
            only_to: 0,
            strength: 100,
            intensify: false,
            stages: Vec::new(),
            event: String::new(),
            repeat: 1,
            only_during_event: false,
            frames: Vec::new(),
            linear: false,
        }
    }
}

/// Whether other apps can use this name to trigger an animation. Names are part of a web address.
pub fn is_event_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

impl Animation {
    /// Cycle length for a heart rate. `None` means that there is nothing to follow right now.
    pub fn cycle_ms(&self, bpm: Option<u16>) -> Option<f32> {
        match self.timing {
            Timing::Heart => bpm.map(|bpm| 60_000.0 * f32::from(self.beats) / f32::from(bpm.max(1))),
            Timing::Fixed | Timing::Event | Timing::Appear | Timing::Change | Timing::Zone => {
                Some(self.duration_ms as f32)
            }
            Timing::Stages => {
                let reached = self.stages.iter().filter(|stage| bpm.is_some_and(|bpm| bpm >= stage.from));
                let stage = reached.max_by_key(|stage| stage.from);
                Some(stage.map_or(self.duration_ms, |stage| stage.duration_ms) as f32)
            }
        }
    }

    /// Whether the heart rate is where this animation is supposed to play.
    pub fn is_wanted(&self, bpm: Option<u16>) -> bool {
        let Some(bpm) = bpm else { return self.only_from == 0 && self.only_to == 0 };
        bpm >= self.only_from && (self.only_to == 0 || bpm <= self.only_to)
    }

    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if !DURATIONS_MS.contains(&self.duration_ms)
            || self.stages.iter().any(|stage| !DURATIONS_MS.contains(&stage.duration_ms))
        {
            return Err("An animation cycle must take between 0.1 and 60 seconds.");
        }
        if self.stages.len() > MAX_STAGES || self.stages.iter().any(|stage| stage.from > 250) {
            return Err("An animation can have at most 10 stages, up to 250 BPM.");
        }
        if !(1..=32).contains(&self.beats) || self.delay_ms > 60_000 {
            return Err("An animation can take up to 32 heartbeats and start up to a minute late.");
        }
        if self.only_to != 0 && self.only_to < self.only_from {
            return Err("The end of a range must be higher than its start.");
        }
        if self.strength > 400 || !(1..=100).contains(&self.repeat) {
            return Err("Animation strength or repeat count is out of range.");
        }
        if !self.event.is_empty() && !is_event_name(&self.event) {
            return Err("Event names can hold up to 32 lowercase letters, digits and dashes.");
        }
        let within = |value: f32, low: f32, high: f32| (low..=high).contains(&value);
        let frame_ok = |frame: &Frame| {
            within(frame.at, 0.0, 100.0)
                && within(frame.scale, 0.0, 1000.0)
                && [frame.x, frame.y].iter().all(|offset| within(*offset, -1000.0, 1000.0))
                && within(frame.rotate, -3600.0, 3600.0)
                && within(frame.skew, -80.0, 80.0)
                && within(frame.opacity, 0.0, 100.0)
                && [frame.scale_x, frame.scale_y].iter().all(|scale| within(*scale, -1000.0, 1000.0))
                && within(frame.blur, 0.0, 100.0)
                && within(frame.hue, -3600.0, 3600.0)
                && within(frame.brightness, 0.0, 1000.0)
        };
        if self.frames.len() > MAX_FRAMES || !self.frames.iter().all(frame_ok) {
            return Err("A custom animation can have at most 20 steps, and one of them is out of range.");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_take_over_as_the_heart_speeds_up() {
        let animation = Animation {
            timing: Timing::Stages,
            duration_ms: 2000,
            // Out of order on purpose: people add stages as they think of them.
            stages: vec![Stage { from: 150, duration_ms: 300 }, Stage { from: 100, duration_ms: 800 }],
            ..Default::default()
        };
        let cycle = |bpm| animation.cycle_ms(bpm).unwrap();
        assert_eq!([None, Some(99), Some(100), Some(149), Some(190)].map(cycle), [2000.0, 2000.0, 800.0, 800.0, 300.0]);
    }

    #[test]
    fn heart_timing_needs_a_heart() {
        let animation = Animation::default();
        assert_eq!(animation.cycle_ms(Some(120)), Some(500.0));
        assert_eq!(animation.cycle_ms(None), None);
    }

    #[test]
    fn nonsense_is_refused() {
        assert!(Animation::default().validate().is_ok());
        assert!(Animation { duration_ms: 0, ..Default::default() }.validate().is_err());
        assert!(Animation { event: "a/b".into(), ..Default::default() }.validate().is_err());
        let frames = vec![Frame { x: f32::NAN, ..Default::default() }];
        assert!(Animation { frames, ..Default::default() }.validate().is_err());
    }
}
