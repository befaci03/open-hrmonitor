//! Works out where animated elements are at a given moment. Rust twin of web/assets/motion.js.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use hrm_protocol::{Animation, ConditionKind, Easing, Effect, Element, Frame, Timing};
use serde::Deserialize;

/// Keys are redrawn at most this often. They are tiny and every image has to go through USB.
pub const STEP: Duration = Duration::from_millis(100);

#[derive(Deserialize)]
struct Movement {
    frames: Vec<Frame>,
    #[serde(default)]
    linear: bool,
}

static EFFECTS: LazyLock<HashMap<Effect, Movement>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../web/assets/effects.json")).expect("effects.json is checked by a test")
});

/// A fixed point in time, so that all keys move in step.
pub static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);

/// Everything that decides which part of its cycle an animation is in.
pub struct Clock<'a> {
    pub now: Instant,
    /// Heart rate and its share of the maximum in percent. `None` while offline.
    pub pulse: Option<(u16, u32)>,
    /// When the heart last beat, as far as we pretend to know.
    pub last_beat: Instant,
    /// How many beats there were before that one.
    pub beats: u64,
    /// When readings started, the number changed and the zone changed.
    pub started: Option<Instant>,
    pub changed: Option<Instant>,
    pub moved_on: Option<Instant>,
    pub events: &'a HashMap<String, Instant>,
    /// Off means that everything rests.
    pub running: bool,
}

impl<'a> Clock<'a> {
    /// A clock that does not tick.
    pub fn still(now: Instant, events: &'a HashMap<String, Instant>) -> Self {
        Self {
            now,
            pulse: None,
            last_beat: now,
            beats: 0,
            started: None,
            changed: None,
            moved_on: None,
            events,
            running: false,
        }
    }
}

/// Where an element is, compared to its place in the layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub rotate: f32,
    pub skew: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub opacity: f32,
    pub blur: f32,
    pub hue: f32,
    pub brightness: f32,
}

impl Pose {
    pub const REST: Self = Self {
        x: 0.0,
        y: 0.0,
        rotate: 0.0,
        skew: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        opacity: 1.0,
        blur: 0.0,
        hue: 0.0,
        brightness: 1.0,
    };
}

/// How far into its cycle an animation is, from 0 to 1. `None` while it rests.
fn phase(animation: &Animation, element: &Element, clock: &Clock) -> Option<f32> {
    if !clock.running || !animation.is_wanted(clock.pulse.map(|(bpm, _)| bpm)) {
        return None;
    }
    let cycle = Duration::from_secs_f32(animation.cycle_ms(clock.pulse.map(|(bpm, _)| bpm))? / 1000.0);
    let delay = Duration::from_millis(animation.delay_ms.into());
    let since = |start: Instant| clock.now.checked_duration_since(start + delay);
    let once = |start: Option<Instant>| since(start?).filter(|elapsed| *elapsed < cycle * u32::from(animation.repeat));
    let elapsed = match animation.timing {
        Timing::Heart => {
            let beat = cycle / u32::from(animation.beats);
            let done = beat * (clock.beats % u64::from(animation.beats)) as u32;
            // Rest at the end if the next beat is late.
            (since(clock.last_beat)? + done).min(cycle.mul_f32(0.9999))
        }
        Timing::Fixed | Timing::Stages => since(*EPOCH)?,
        Timing::Event => once(clock.events.get(&animation.event).copied())?,
        Timing::Change => once(clock.changed)?,
        Timing::Zone => once(clock.moved_on)?,
        // An element that waits for a zone shows up when the zone changes.
        Timing::Appear if element.condition.kind == ConditionKind::Zone => once(clock.moved_on.or(clock.started))?,
        Timing::Appear => once(clock.started)?,
    };
    Some((elapsed.as_secs_f32() / cycle.as_secs_f32()).fract())
}

/// Whether this element looks different a moment from now.
pub fn is_moving(element: &Element, clock: &Clock) -> bool {
    element.animations.iter().any(|animation| phase(animation, element, clock).is_some())
}

pub fn pose(animation: &Animation, element: &Element, clock: &Clock) -> Pose {
    let Some(phase) = phase(animation, element, clock) else {
        let hidden = animation.timing == Timing::Event && animation.only_during_event;
        return Pose { opacity: if hidden { 0.0 } else { 1.0 }, ..Pose::REST };
    };
    let (frames, linear) = match animation.effect {
        Effect::Custom => (&animation.frames, animation.linear),
        effect => {
            EFFECTS.get(&effect).map_or((&animation.frames, false), |movement| (&movement.frames, movement.linear))
        }
    };
    let easing = match animation.easing {
        Easing::Auto if linear => Easing::Linear,
        Easing::Auto => Easing::Smooth,
        easing => easing,
    };
    let frame = blend(frames, easing, if animation.reverse { 1.0 - phase } else { phase } * 100.0);
    let percent = clock.pulse.map_or(50.0, |(_, percent)| percent as f32);
    let boost = if animation.intensify { 0.4 + percent / 80.0 } else { 1.0 };
    let k = f32::from(animation.strength) / 100.0 * boost;
    let part = |percent: f32| 1.0 + (percent / 100.0 - 1.0) * k;
    Pose {
        x: frame.x / 100.0 * element.w * k,
        y: frame.y / 100.0 * element.h * k,
        rotate: frame.rotate * k,
        skew: (frame.skew * k).clamp(-89.0, 89.0),
        scale_x: part(frame.scale).max(0.0) * part(frame.scale_x),
        scale_y: part(frame.scale).max(0.0) * part(frame.scale_y),
        opacity: part(frame.opacity).clamp(0.0, 1.0),
        blur: frame.blur * k,
        hue: frame.hue,
        brightness: part(frame.brightness).max(0.0),
    }
}

/// The frame between the two that surround `at`. Cycles start and end at rest unless told otherwise.
fn blend(frames: &[Frame], easing: Easing, at: f32) -> Frame {
    let mut before = Frame::default();
    let mut after = Frame { at: 100.0, ..Frame::default() };
    for frame in frames {
        if frame.at <= at && frame.at >= before.at {
            before = *frame;
        }
    }
    for frame in frames.iter().rev() {
        if frame.at > at && frame.at <= after.at {
            after = *frame;
        }
    }
    let t = ((at - before.at) / (after.at - before.at).max(0.001)).clamp(0.0, 1.0);
    // Close enough to the ease-in-out of browsers.
    let t = match easing {
        Easing::Linear => t,
        Easing::Springy => 1.0 + 2.70158 * (t - 1.0).powi(3) + 1.70158 * (t - 1.0).powi(2),
        Easing::Jumpy => 0.0,
        Easing::Auto | Easing::Smooth => t * t * (3.0 - 2.0 * t),
    };
    let mix = |from: f32, to: f32| from + (to - from) * t;
    Frame {
        at,
        scale: mix(before.scale, after.scale),
        x: mix(before.x, after.x),
        y: mix(before.y, after.y),
        rotate: mix(before.rotate, after.rotate),
        skew: mix(before.skew, after.skew),
        opacity: mix(before.opacity, after.opacity),
        scale_x: mix(before.scale_x, after.scale_x),
        scale_y: mix(before.scale_y, after.scale_y),
        blur: mix(before.blur, after.blur),
        hue: mix(before.hue, after.hue),
        brightness: mix(before.brightness, after.brightness),
    }
}

#[cfg(test)]
mod tests {
    use hrm_protocol::Stage;

    use super::*;

    fn at(animation: &Animation, after_ms: u64, events: &HashMap<String, Instant>) -> Pose {
        let start = *EPOCH;
        let clock = Clock {
            now: start + Duration::from_millis(after_ms),
            pulse: Some((60, 50)),
            last_beat: start,
            beats: 0,
            started: None,
            changed: None,
            moved_on: None,
            events,
            running: true,
        };
        pose(animation, &Element::default(), &clock)
    }

    #[test]
    fn every_effect_moves_and_returns_to_rest() {
        // An effect that is missing from the enum would not even load.
        assert_eq!(EFFECTS.len(), 36);
        for effect in EFFECTS.keys().copied() {
            let animation = Animation { effect, timing: Timing::Fixed, duration_ms: 1000, ..Default::default() };
            let poses: Vec<_> = (0..20).map(|step| at(&animation, step * 50, &HashMap::new())).collect();
            let settled = EFFECTS[&effect].frames.last().unwrap();
            assert!(settled.scale == 100.0 && settled.opacity == 100.0 && settled.x == 0.0, "{effect:?}");
            assert!(poses.iter().any(|pose| *pose != Pose::REST), "{effect:?} does nothing");
        }
    }

    #[test]
    fn events_play_as_often_as_asked_and_then_hide_again() {
        let animation = Animation {
            effect: Effect::Pulse,
            timing: Timing::Event,
            event: "cheer".into(),
            repeat: 2,
            only_during_event: true,
            ..Default::default()
        };
        assert_eq!(at(&animation, 500, &HashMap::new()).opacity, 0.0);
        let events = HashMap::from([("cheer".to_owned(), *EPOCH)]);
        assert!(at(&animation, 1500, &events).scale_x > 1.1);
        assert_eq!(at(&animation, 2500, &events).opacity, 0.0);
    }

    #[test]
    fn custom_steps_work_in_any_order() {
        let step = |at, x| Frame { at, x, ..Default::default() };
        let animation = Animation {
            effect: Effect::Custom,
            timing: Timing::Stages,
            duration_ms: 9000,
            stages: vec![Stage { from: 50, duration_ms: 1000 }],
            frames: vec![step(75.0, 100.0), step(25.0, 50.0)],
            linear: true,
            ..Default::default()
        };
        let x = |ms| at(&animation, ms, &HashMap::new()).x.round();
        assert_eq!([0, 250, 500, 750, 875].map(x), [0.0, 50.0, 75.0, 100.0, 50.0]);
    }
}
