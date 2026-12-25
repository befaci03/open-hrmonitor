//! Works out where animated elements are at a given moment. Rust twin of web/assets/motion.js.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use hrm_protocol::{Animation, Effect, Element, Frame, Timing};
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
    pub events: &'a HashMap<String, Instant>,
    /// Off means that everything rests.
    pub running: bool,
}

/// Where an element is, compared to its place in the layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub rotate: f32,
    pub skew: f32,
    pub scale: f32,
    pub opacity: f32,
}

impl Pose {
    pub const REST: Self = Self { x: 0.0, y: 0.0, rotate: 0.0, skew: 0.0, scale: 1.0, opacity: 1.0 };
}

/// How far into its cycle an animation is, from 0 to 1. `None` while it rests.
fn phase(animation: &Animation, clock: &Clock) -> Option<f32> {
    if !clock.running {
        return None;
    }
    let cycle = Duration::from_secs_f32(animation.cycle_ms(clock.pulse.map(|(bpm, _)| bpm))? / 1000.0);
    let since = |start: Instant| clock.now.saturating_duration_since(start);
    let elapsed = match animation.timing {
        Timing::Heart => since(clock.last_beat).min(cycle),
        Timing::Fixed | Timing::Stages => since(*EPOCH),
        Timing::Event => {
            let elapsed = since(*clock.events.get(&animation.event)?);
            if elapsed >= cycle * u32::from(animation.repeat) {
                return None;
            }
            elapsed
        }
    };
    Some((elapsed.as_secs_f32() / cycle.as_secs_f32()).fract())
}

/// Whether this element looks different a moment from now.
pub fn is_moving(element: &Element, clock: &Clock) -> bool {
    element.animations.iter().any(|animation| phase(animation, clock).is_some())
}

pub fn pose(animation: &Animation, element: &Element, clock: &Clock) -> Pose {
    let Some(phase) = phase(animation, clock) else {
        let hidden = animation.timing == Timing::Event && animation.only_during_event;
        return Pose { opacity: if hidden { 0.0 } else { 1.0 }, ..Pose::REST };
    };
    let (frames, linear) = match animation.effect {
        Effect::Custom => (&animation.frames, animation.linear),
        effect => {
            EFFECTS.get(&effect).map_or((&animation.frames, false), |movement| (&movement.frames, movement.linear))
        }
    };
    let frame = blend(frames, linear, phase * 100.0);
    let percent = clock.pulse.map_or(50.0, |(_, percent)| percent as f32);
    let boost = if animation.intensify { 0.4 + percent / 80.0 } else { 1.0 };
    let k = f32::from(animation.strength) / 100.0 * boost;
    Pose {
        x: frame.x / 100.0 * element.w * k,
        y: frame.y / 100.0 * element.h * k,
        rotate: frame.rotate * k,
        skew: (frame.skew * k).clamp(-89.0, 89.0),
        scale: (1.0 + (frame.scale / 100.0 - 1.0) * k).max(0.0),
        opacity: (1.0 + (frame.opacity / 100.0 - 1.0) * k).clamp(0.0, 1.0),
    }
}

/// The frame between the two that surround `at`. Cycles start and end at rest unless told otherwise.
fn blend(frames: &[Frame], linear: bool, at: f32) -> Frame {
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
    let t = if linear { t } else { t * t * (3.0 - 2.0 * t) };
    let mix = |from: f32, to: f32| from + (to - from) * t;
    Frame {
        at,
        scale: mix(before.scale, after.scale),
        x: mix(before.x, after.x),
        y: mix(before.y, after.y),
        rotate: mix(before.rotate, after.rotate),
        skew: mix(before.skew, after.skew),
        opacity: mix(before.opacity, after.opacity),
    }
}

#[cfg(test)]
mod tests {
    use hrm_protocol::Stage;

    use super::*;

    const EFFECT_NAMES: [Effect; 10] = [
        Effect::Beat,
        Effect::Pulse,
        Effect::Wave,
        Effect::Bounce,
        Effect::Float,
        Effect::Swing,
        Effect::Shake,
        Effect::Spin,
        Effect::Blink,
        Effect::Pop,
    ];

    fn at(animation: &Animation, after_ms: u64, events: &HashMap<String, Instant>) -> Pose {
        let start = *EPOCH;
        let clock = Clock {
            now: start + Duration::from_millis(after_ms),
            pulse: Some((60, 50)),
            last_beat: start,
            events,
            running: true,
        };
        pose(animation, &Element::default(), &clock)
    }

    #[test]
    fn every_effect_moves_and_returns_to_rest() {
        assert_eq!(EFFECTS.len(), EFFECT_NAMES.len());
        for effect in EFFECT_NAMES {
            let animation = Animation { effect, timing: Timing::Fixed, duration_ms: 1000, ..Default::default() };
            let poses: Vec<_> = (0..20).map(|step| at(&animation, step * 50, &HashMap::new())).collect();
            assert_eq!(poses[0], Pose::REST, "{effect:?}");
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
        assert!(at(&animation, 1500, &events).scale > 1.1);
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
