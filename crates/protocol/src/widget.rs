//! What a widget looks like.
//!
//! Whatever the owner picks in the dashboard boils down to a [`Layout`]: a canvas with a list of
//! elements on it. Presets are turned into one here, on the server, so that the web page and the
//! OpenDeck plugin only need to know how to draw layouts and always agree with each other.

use serde::{Deserialize, Serialize};

use crate::animation::{Animation, MAX_ANIMATIONS, is_event_name};
use crate::paint::{Background, BackgroundKind, Gradient};
use crate::{Alert, Reading, Zones, is_color};

pub const MAX_ELEMENTS: usize = 50;
/// Where the server hands out uploaded pictures. The rest of the path is their id.
pub const PICTURE_PATH: &str = "/i/";
pub const MAX_CODE: usize = 100_000;
pub const MAX_SOUNDS: usize = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetMode {
    /// A ready-made look with a few knobs.
    #[default]
    Preset,
    /// A layout built in the visual editor.
    Custom,
    /// HTML, CSS and JavaScript written by hand.
    Code,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetConfig {
    pub mode: WidgetMode,
    // All three are kept, so switching modes back and forth never throws work away.
    #[serde(deserialize_with = "upgraded")]
    pub preset: Preset,
    pub layout: Layout,
    pub code: Code,
    pub animate: bool,
    pub hide_when_offline: bool,
    /// Readings older than this count as offline. Raise it for bands that sync late.
    pub stale_after_s: u32,
    /// Hold everything back by this much, to stay in step with a stream that lags behind.
    pub delay_ms: u32,
    pub sounds: Vec<Sound>,
}

impl Default for WidgetConfig {
    fn default() -> Self {
        Self {
            mode: WidgetMode::default(),
            preset: Preset::default(),
            layout: Preset::default().layout(),
            code: Code::default(),
            animate: true,
            hide_when_offline: true,
            stale_after_s: 15,
            delay_ms: 0,
            sounds: Vec::new(),
        }
    }
}

/// When a [`Sound`] plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cue {
    /// With every heartbeat.
    #[default]
    Beat,
    AlertLow,
    AlertHigh,
    /// The heart moved on to a higher zone.
    ZoneUp,
    ZoneDown,
    /// Another app opened the trigger link with the name in [`Sound::event`].
    Event,
    /// Readings came in after a while without.
    Start,
    Stop,
}

/// Sounds that are made on the spot, so nothing has to be downloaded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Voice {
    /// The two thuds of a heart.
    #[default]
    Heart,
    /// A deeper one, for horror games.
    Deep,
    /// The beep of a hospital monitor.
    Monitor,
    Tick,
    Chime,
    Alarm,
    Drum,
    Drop,
    /// The file behind [`Sound::url`].
    File,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub cue: Cue,
    pub voice: Voice,
    /// Percent.
    pub volume: u8,
    /// Louder the closer the heart rate gets to its maximum.
    pub intensify: bool,
    /// Heartbeats are only heard from this heart rate on.
    pub from: u16,
    pub event: String,
    pub url: String,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            cue: Cue::default(),
            voice: Voice::default(),
            volume: 60,
            intensify: false,
            from: 0,
            event: String::new(),
            url: String::new(),
        }
    }
}

impl Sound {
    fn validate(&self) -> Result<(), &'static str> {
        if self.volume > 100 || self.from > 250 {
            return Err("A sound is too loud or starts too late.");
        }
        if !self.event.is_empty() && !is_event_name(&self.event) {
            return Err("Event names can hold up to 32 lowercase letters, digits and dashes.");
        }
        if !self.url.is_empty() && !is_upload(&self.url) {
            return Err("A sound of your own has to be uploaded.");
        }
        Ok(())
    }
}

/// A widget with everything a viewer needs to draw it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResolvedWidget {
    /// Always present. For hand-written widgets this is the look to fall back to in places that
    /// cannot run HTML, such as a Stream Deck key.
    pub layout: Layout,
    /// Only set for hand-written widgets.
    pub code: Option<Code>,
    pub zones: Zones,
    pub animate: bool,
    pub hide_when_offline: bool,
    pub stale_after_s: u32,
    #[serde(default)]
    pub delay_ms: u32,
    #[serde(default)]
    pub sounds: Vec<Sound>,
}

impl WidgetConfig {
    pub fn resolve(self, zones: Zones) -> ResolvedWidget {
        let (layout, code) = match self.mode {
            WidgetMode::Preset => (self.preset.layout(), None),
            WidgetMode::Custom => (self.layout, None),
            WidgetMode::Code => (self.preset.layout(), Some(self.code)),
        };
        ResolvedWidget {
            layout,
            code,
            zones,
            animate: self.animate,
            hide_when_offline: self.hide_when_offline,
            stale_after_s: self.stale_after_s,
            delay_ms: self.delay_ms,
            sounds: self.sounds,
        }
    }

    /// Explain what is wrong with this configuration, if anything.
    pub fn validate(&self) -> Result<(), String> {
        if !(5..=86_400).contains(&self.stale_after_s) {
            return Err("The offline delay must be between 5 seconds and 24 hours.".into());
        }
        if [&self.code.html, &self.code.css, &self.code.js].iter().any(|part| part.len() > MAX_CODE) {
            return Err(format!("Each code tab can hold at most {} kB.", MAX_CODE / 1000));
        }
        if self.delay_ms > 120_000 {
            return Err("A widget can be held back by at most two minutes.".into());
        }
        if self.sounds.len() > MAX_SOUNDS {
            return Err("A widget can have at most 10 sounds.".into());
        }
        self.sounds.iter().try_for_each(Sound::validate)?;
        self.preset.validate()?;
        check_size(self.code.width, self.code.height)?;
        self.layout.validate()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Code {
    pub html: String,
    pub css: String,
    pub js: String,
    /// The size it was designed for, in pixels. It still has to cope with others.
    pub width: u16,
    pub height: u16,
}

impl Default for Code {
    fn default() -> Self {
        Self {
            html: include_str!("../templates/widget.html").into(),
            css: include_str!("../templates/widget.css").into(),
            js: include_str!("../templates/widget.js").into(),
            width: 420,
            height: 160,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    /// Canvas size in pixels. Viewers scale it to whatever room they have.
    pub width: u16,
    pub height: u16,
    pub background: Background,
    /// Drawn in order, so later elements sit on top.
    pub elements: Vec<Element>,
}

impl Default for Layout {
    fn default() -> Self {
        Self { width: 420, height: 160, background: Background::default(), elements: Vec::new() }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElementKind {
    /// Words and numbers. See [`Element::text`] for the placeholders.
    #[default]
    Text,
    Heart,
    /// Chart of the last [`Element::seconds`] seconds.
    Trace,
    /// Circular gauge between [`Element::min`] and [`Element::max`].
    Ring,
    /// Straight gauge between [`Element::min`] and [`Element::max`].
    Bar,
    /// Five segments with the current zone lit up.
    Zones,
    Box,
    Image,
    /// Speedometer between [`Element::min`] and [`Element::max`].
    Speedo,
    /// Rings that spread out with every heartbeat.
    Ripple,
    /// Small things that float past, faster with a faster heart.
    Particles,
}

/// What gauges show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    #[default]
    Bpm,
    Min,
    Avg,
    Max,
    Hrv,
    Battery,
}

/// Outline of a [`ElementKind::Box`], and what [`ElementKind::Particles`] are made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    #[default]
    Rectangle,
    Ellipse,
    Triangle,
    Diamond,
    Hexagon,
    Star,
    Heart,
    Drop,
    Bolt,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionKind {
    #[default]
    Always,
    /// Zones from [`Condition::from`] to [`Condition::to`].
    Zone,
    Bpm,
    /// Percent of the maximum heart rate.
    Percent,
    /// Somebody is measuring.
    Measuring,
    AlertLow,
    AlertHigh,
    Battery,
    Hrv,
}

/// When an element is there. Ranges include both ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Condition {
    pub kind: ConditionKind,
    pub from: u16,
    pub to: u16,
    /// Show it whenever the condition does not hold.
    pub invert: bool,
}

impl Default for Condition {
    fn default() -> Self {
        Self { kind: ConditionKind::Always, from: 4, to: 5, invert: false }
    }
}

impl Condition {
    pub fn holds(&self, reading: Option<&Reading>, max_hr: u16) -> bool {
        let within = |value: u16| (self.from..=self.to).contains(&value);
        let met = match self.kind {
            ConditionKind::Always => return true,
            ConditionKind::Measuring => reading.is_some(),
            // Without a reading there is nothing to compare, and nothing to turn around either.
            _ => {
                let Some(reading) = reading else { return false };
                let percent = u32::from(reading.bpm) * 100 + u32::from(max_hr) / 2;
                match self.kind {
                    ConditionKind::Zone => within(reading.zone.into()),
                    ConditionKind::Bpm => within(reading.bpm),
                    ConditionKind::Percent => within((percent / u32::from(max_hr.max(1))) as u16),
                    ConditionKind::AlertLow => reading.alert == Some(Alert::Low),
                    ConditionKind::AlertHigh => reading.alert == Some(Alert::High),
                    ConditionKind::Battery => reading.battery.is_some_and(|battery| within(battery.into())),
                    ConditionKind::Hrv => reading.hrv.is_some_and(within),
                    ConditionKind::Always | ConditionKind::Measuring => true,
                }
            }
        };
        met != self.invert
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

/// How a [`ElementKind::Trace`] is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartStyle {
    #[default]
    Line,
    /// A line with a tinted area below it.
    Area,
    Bars,
    /// Looks like a hospital monitor. Made up from the heart rate, not an actual ECG.
    Ecg,
}

/// One thing on the canvas. Kinds ignore the fields that make no sense for them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Element {
    pub kind: ElementKind,
    /// What the editor calls it. Empty for a name that fits the kind.
    pub name: String,
    /// Never drawn.
    pub hidden: bool,
    /// The editor leaves it where it is.
    pub locked: bool,
    pub condition: Condition,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Degrees, clockwise.
    pub rotation: f32,
    /// Percent.
    pub opacity: u8,
    pub color: String,
    /// Use the color of the current zone instead of `color`.
    pub zone_color: bool,
    /// Replaces `color`. With `zone_color`, the zone sets its first color.
    pub gradient: Gradient,
    pub shadow: bool,
    pub shadow_color: String,
    pub shadow_opacity: u8,
    pub shadow_blur: f32,
    pub shadow_x: f32,
    pub shadow_y: f32,
    /// Thickness of a line around texts, hearts and boxes.
    pub outline: f32,
    pub outline_color: String,
    pub animations: Vec<Animation>,

    /// May contain `{bpm}`, `{min}`, `{avg}`, `{max}`, `{zone}`, `{zone_name}`, `{percent}`, `{hrv}` and
    /// `{battery}`.
    pub text: String,
    pub font: String,
    pub size: f32,
    /// 100 (thin) to 900 (black).
    pub weight: u16,
    /// Letter width in percent, 62 (condensed) to 125 (expanded).
    pub stretch: u8,
    pub align: Align,
    /// Extra room between letters.
    pub spacing: f32,
    /// Let digits roll like in an old counter.
    pub rolling: bool,

    pub shape: Shape,
    /// Hearts and boxes fill up from the bottom instead of being solid.
    pub filling: bool,
    pub metric: Metric,
    /// Split bars into this many lamps. Zero keeps them whole.
    pub segments: u8,
    /// How far rings and speedometers go around, in degrees.
    pub sweep: u16,
    /// Opacity of the part of a gauge that is not reached, in percent.
    pub track: u8,
    /// How many rings or particles there are at once.
    pub count: u8,
    /// How fast particles move, in percent.
    pub speed: u16,
    /// Which way particles go, in degrees. 0 is up.
    pub direction: f32,

    /// Line thickness of traces and rings.
    pub stroke: f32,
    /// Corner radius of boxes, bars and images.
    pub radius: f32,
    pub chart: ChartStyle,
    /// Time span of charts.
    pub seconds: u16,
    /// Lines behind a chart.
    pub grid: bool,
    /// Numbers beside a chart, `size` pixels tall.
    pub labels: bool,
    /// Make charts cover `min` to `max` instead of following the readings.
    pub fixed_range: bool,
    /// Range of gauges and charts. A `max` of zero stands for the owner's maximum heart rate, or for 100
    /// where the metric is not a heart rate.
    pub min: u16,
    pub max: u16,
    /// Address of a picture, either http(s) or an upload. Hearts show it in place of their shape.
    pub url: String,
}

impl Default for Element {
    fn default() -> Self {
        Self {
            kind: ElementKind::Text,
            name: String::new(),
            hidden: false,
            locked: false,
            condition: Condition::default(),
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 100.0,
            rotation: 0.0,
            opacity: 100,
            color: "#ffffff".into(),
            zone_color: false,
            gradient: Gradient::default(),
            shadow: false,
            shadow_color: "#000000".into(),
            shadow_opacity: 60,
            shadow_blur: 4.0,
            shadow_x: 0.0,
            shadow_y: 2.0,
            outline: 0.0,
            outline_color: "#000000".into(),
            animations: Vec::new(),
            text: String::new(),
            font: "Archivo".into(),
            size: 32.0,
            weight: 600,
            stretch: 100,
            align: Align::Center,
            spacing: 0.0,
            rolling: false,
            shape: Shape::Rectangle,
            filling: false,
            metric: Metric::Bpm,
            segments: 0,
            sweep: 270,
            track: 22,
            count: 12,
            speed: 100,
            direction: 0.0,
            stroke: 6.0,
            radius: 0.0,
            chart: ChartStyle::Line,
            seconds: 60,
            grid: false,
            labels: false,
            fixed_range: false,
            min: 40,
            max: 0,
            url: String::new(),
        }
    }
}

const BAD_PICTURE: &str = "Picture links must start with https:// and be shorter than 2000 characters.";

fn is_upload(url: &str) -> bool {
    let is_id = |id: &str| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit());
    url.strip_prefix(PICTURE_PATH).is_some_and(is_id)
}

/// Whether this is empty, a web address or an upload.
fn is_picture(url: &str) -> bool {
    url.is_empty()
        || is_upload(url)
        || (url.len() < 2000 && (url.starts_with("https://") || url.starts_with("http://")))
}

fn check_animations(animations: &[Animation]) -> Result<(), &'static str> {
    if animations.len() > MAX_ANIMATIONS {
        return Err("An element can have at most 4 animations.");
    }
    animations.iter().try_for_each(Animation::validate)
}

fn check_size(width: u16, height: u16) -> Result<(), String> {
    if (16..=3840).contains(&width) && (16..=3840).contains(&height) {
        Ok(())
    } else {
        Err("A widget must be between 16 and 3840 pixels on each side.".into())
    }
}

impl Element {
    fn validate(&self) -> Result<(), &'static str> {
        let within = |value: f32, low: f32, high: f32| (low..=high).contains(&value);
        if ![self.x, self.y].iter().all(|value| within(*value, -8000.0, 8000.0))
            || ![self.w, self.h].iter().all(|value| within(*value, 1.0, 8000.0))
            || !within(self.rotation, -360.0, 360.0)
        {
            return Err("An element is too large or too far off the canvas.");
        }
        if ![&self.color, &self.shadow_color, &self.outline_color].iter().all(|color| is_color(color)) {
            return Err("Colors must look like #1a2b3c.");
        }
        self.gradient.validate()?;
        if self.name.chars().count() > 64 {
            return Err("The name of an element can be at most 64 characters.");
        }
        if self.shadow_opacity > 100
            || !within(self.shadow_blur, 0.0, 200.0)
            || ![self.shadow_x, self.shadow_y].iter().all(|offset| within(*offset, -500.0, 500.0))
            || !within(self.outline, 0.0, 200.0)
            || !within(self.spacing, -100.0, 500.0)
        {
            return Err("The shadow, outline or letter spacing is out of range.");
        }
        if self.segments > 60
            || !(30..=360).contains(&self.sweep)
            || self.track > 100
            || !(1..=60).contains(&self.count)
            || !(10..=500).contains(&self.speed)
            || !within(self.direction, -360.0, 360.0)
        {
            return Err("A setting of a gauge or of particles is out of range.");
        }
        if self.condition.from > self.condition.to {
            return Err("The end of a condition must not be lower than its start.");
        }
        if self.opacity > 100 || !within(self.stroke, 0.0, 500.0) || !within(self.radius, 0.0, 4000.0) {
            return Err("Opacity, thickness or corner radius is out of range.");
        }
        if !within(self.size, 4.0, 4000.0) || !(100..=900).contains(&self.weight) || !(62..=125).contains(&self.stretch)
        {
            return Err("Text size, weight or width is out of range.");
        }
        if self.text.chars().count() > 200 {
            return Err("A text can be at most 200 characters.");
        }
        let font_ok = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_');
        if self.font.chars().count() > 64 || !self.font.chars().all(font_ok) {
            return Err("Font names can only contain letters, digits, spaces and dashes.");
        }
        if !(3..=300).contains(&self.seconds) {
            return Err("Charts can cover between 3 and 300 seconds.");
        }
        if self.max != 0 && self.max <= self.min {
            return Err("The end of a range must be higher than its start.");
        }
        if !is_picture(&self.url) {
            return Err(BAD_PICTURE);
        }
        check_animations(&self.animations)?;
        Ok(())
    }
}

impl Layout {
    pub fn validate(&self) -> Result<(), String> {
        check_size(self.width, self.height)?;
        if self.elements.len() > MAX_ELEMENTS {
            return Err(format!("A widget can have at most {MAX_ELEMENTS} elements."));
        }
        self.background.validate()?;
        if !is_picture(&self.background.url) {
            return Err(BAD_PICTURE.into());
        }
        self.elements.iter().try_for_each(Element::validate).map_err(Into::into)
    }

    /// Every address of a picture in here.
    pub fn pictures(&mut self) -> impl Iterator<Item = &mut String> {
        std::iter::once(&mut self.background.url).chain(self.elements.iter_mut().map(|element| &mut element.url))
    }

    /// Fit everything onto a canvas of another size. Zero means: whatever keeps the proportions.
    fn fitted(mut self, width: u16, height: u16) -> Self {
        let (old_width, old_height) = (f32::from(self.width), f32::from(self.height));
        let (width, height) = match (width, height) {
            (0, 0) => return self,
            (width, 0) => (f32::from(width), old_height * f32::from(width) / old_width),
            (0, height) => (old_width * f32::from(height) / old_height, f32::from(height)),
            (width, height) => (f32::from(width), f32::from(height)),
        };
        let (width, height) = (width.round().clamp(16.0, 3840.0), height.round().clamp(16.0, 3840.0));
        let scale = (width / old_width).min(height / old_height);
        let (left, top) = ((width - old_width * scale) / 2.0, (height - old_height * scale) / 2.0);
        for element in &mut self.elements {
            element.x = left + element.x * scale;
            element.y = top + element.y * scale;
            let Element { w, h, size, stroke, radius, spacing, outline, shadow_blur, shadow_x, shadow_y, .. } = element;
            for length in [w, h, size, stroke, radius, spacing, outline, shadow_blur, shadow_x, shadow_y] {
                *length *= scale;
            }
            element.w = element.w.max(1.0);
            element.h = element.h.max(1.0);
            element.size = element.size.max(4.0);
        }
        self.width = width as u16;
        self.height = height as u16;
        self
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresetStyle {
    #[default]
    Pulse,
    Minimal,
    Trace,
    Ring,
    Zones,
    Stats,
    /// A speedometer.
    Speedo,
    /// A heart that fills up.
    Filling,
    /// Digits that roll.
    Counter,
    /// A hospital monitor.
    Monitor,
    /// Rings that spread with every beat.
    Ripple,
    /// A row of lamps.
    Lamps,
    /// Hearts that float up.
    Hearts,
    /// A colorful card.
    Card,
}

/// Turn settings of earlier versions into their successors.
fn upgraded<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Preset, D::Error> {
    let mut preset = Preset::deserialize(deserializer)?;
    let (color, opacity) = (preset.background_color.take(), preset.background_opacity.take());
    if let Some(opacity) = opacity.filter(|opacity| *opacity > 0 && preset.background.kind == BackgroundKind::None) {
        preset.background.kind = BackgroundKind::Solid;
        preset.background.opacity = opacity;
        preset.background.colors[0] = color.unwrap_or_else(|| "#1d1722".into());
    }
    Ok(preset)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preset {
    pub style: PresetStyle,
    pub text_color: String,
    pub accent_color: String,
    /// Replaces the accent color.
    pub gradient: Gradient,
    pub background: Background,
    /// Only read, from before there was `background`.
    #[serde(skip_serializing)]
    #[doc(hidden)]
    pub background_color: Option<String>,
    #[serde(skip_serializing)]
    #[doc(hidden)]
    pub background_opacity: Option<u8>,
    pub font: String,
    /// Letter width of the number in percent, 62 to 125.
    pub stretch: u8,
    pub weight: u16,
    /// Thickness of a line around the words, in percent of their size.
    pub outline: u8,
    pub outline_color: String,
    /// Replace the accent color with the color of the current effort zone.
    pub zone_colors: bool,
    pub shadow: bool,
    pub label: String,
    /// Widget size in pixels. Zero picks the natural size of the style.
    pub width: u16,
    pub height: u16,
    /// Picture to show in place of the heart shape.
    pub heart_image: String,
    pub heart_animations: Vec<Animation>,
}

impl Default for Preset {
    fn default() -> Self {
        Self {
            style: PresetStyle::default(),
            text_color: "#ffffff".into(),
            accent_color: "#e8344e".into(),
            gradient: Gradient::default(),
            background: Background::default(),
            background_color: None,
            background_opacity: None,
            font: "Archivo".into(),
            stretch: 75,
            weight: 800,
            outline: 0,
            outline_color: "#000000".into(),
            zone_colors: false,
            shadow: true,
            label: "BPM".into(),
            width: 0,
            height: 0,
            heart_image: String::new(),
            heart_animations: vec![Animation::default()],
        }
    }
}

impl Preset {
    fn validate(&self) -> Result<(), String> {
        if ![&self.text_color, &self.accent_color, &self.outline_color].iter().all(|c| is_color(c)) {
            return Err("Colors must look like #1a2b3c.".into());
        }
        // The rest ends up in elements, which know their limits.
        self.layout().validate()?;
        if self.outline > 50 {
            return Err("The outline can be at most half as thick as the words are tall.".into());
        }
        if self.label.chars().count() > 32 {
            return Err("The label can be at most 32 characters.".into());
        }
        let or_natural = |length| if length == 0 { 100 } else { length };
        check_size(or_natural(self.width), or_natural(self.height))?;
        if !is_picture(&self.heart_image) {
            return Err(BAD_PICTURE.into());
        }
        check_animations(&self.heart_animations)?;
        Ok(())
    }

    /// Spell the preset out as elements.
    pub fn layout(&self) -> Layout {
        let place = |kind, x: f32, y: f32, w: f32, h: f32| Element { kind, x, y, w, h, ..Default::default() };
        let accent = |element: Element| Element {
            color: self.accent_color.clone(),
            zone_color: self.zone_colors,
            gradient: self.gradient.clone(),
            shadow: self.shadow,
            ..element
        };
        let text = |text: &str, size: f32, x: f32, y: f32, w: f32, h: f32| Element {
            text: text.into(),
            size,
            color: self.text_color.clone(),
            shadow: self.shadow,
            align: Align::Left,
            font: self.font.clone(),
            outline: size * f32::from(self.outline) / 100.0,
            outline_color: self.outline_color.clone(),
            ..place(ElementKind::Text, x, y, w, h)
        };
        let number = |size, x, y, w, h| Element {
            weight: self.weight,
            stretch: self.stretch,
            ..text("{bpm}", size, x, y, w, h)
        };
        let label = |size, x, y, w, h| text(&self.label, size, x, y, w, h);
        let heart = |x, y, w, h| Element {
            url: self.heart_image.clone(),
            animations: self.heart_animations.clone(),
            ..accent(place(Heart, x, y, w, h))
        };
        let centered = |element: Element| Element { align: Align::Center, ..element };

        use ElementKind::{Bar, Heart, Particles, Ring, Ripple, Speedo, Trace};
        let (width, height, mut elements) = match self.style {
            PresetStyle::Pulse => (
                420,
                160,
                vec![
                    heart(24.0, 30.0, 104.0, 100.0),
                    number(130.0, 142.0, 16.0, 190.0, 128.0),
                    label(30.0, 336.0, 92.0, 80.0, 36.0),
                ],
            ),
            PresetStyle::Minimal => (
                240,
                180,
                vec![
                    centered(number(140.0, 10.0, 12.0, 220.0, 116.0)),
                    centered(label(28.0, 10.0, 134.0, 220.0, 34.0)),
                ],
            ),
            PresetStyle::Trace => (
                600,
                180,
                vec![
                    number(116.0, 24.0, 20.0, 170.0, 104.0),
                    label(26.0, 26.0, 128.0, 170.0, 32.0),
                    Element { stroke: 5.0, ..accent(place(Trace, 206.0, 26.0, 370.0, 128.0)) },
                ],
            ),
            PresetStyle::Ring => (
                300,
                300,
                vec![
                    Element { stroke: 20.0, ..accent(place(Ring, 20.0, 20.0, 260.0, 260.0)) },
                    centered(number(110.0, 50.0, 84.0, 200.0, 100.0)),
                    centered(label(26.0, 60.0, 188.0, 180.0, 32.0)),
                ],
            ),
            PresetStyle::Zones => (
                480,
                170,
                vec![
                    number(112.0, 24.0, 14.0, 170.0, 100.0),
                    label(26.0, 200.0, 34.0, 250.0, 32.0),
                    Element { weight: 700, ..accent(text("{zone_name}", 32.0, 200.0, 70.0, 256.0, 38.0)) },
                    Element { radius: 7.0, shadow: self.shadow, ..place(ElementKind::Zones, 24.0, 130.0, 432.0, 14.0) },
                ],
            ),
            PresetStyle::Stats => {
                let mut elements = vec![
                    heart(22.0, 46.0, 72.0, 68.0),
                    number(120.0, 108.0, 20.0, 170.0, 108.0),
                    label(22.0, 110.0, 126.0, 170.0, 28.0),
                ];
                for (row, (name, value)) in
                    [("Low", "{min}"), ("Average", "{avg}"), ("High", "{max}")].iter().enumerate()
                {
                    let y = 24.0 + row as f32 * 42.0;
                    elements.push(Element { opacity: 75, ..text(name, 24.0, 320.0, y, 110.0, 34.0) });
                    elements.push(Element {
                        align: Align::Right,
                        weight: 700,
                        ..text(value, 30.0, 420.0, y, 74.0, 34.0)
                    });
                }
                (520, 170, elements)
            }
            PresetStyle::Speedo => (
                320,
                290,
                vec![
                    Element {
                        labels: true,
                        stroke: 18.0,
                        sweep: 240,
                        size: 17.0,
                        ..accent(place(Speedo, 20.0, 6.0, 280.0, 280.0))
                    },
                    centered(number(76.0, 90.0, 182.0, 140.0, 66.0)),
                    centered(label(20.0, 90.0, 250.0, 140.0, 26.0)),
                ],
            ),
            PresetStyle::Filling => (
                280,
                270,
                vec![
                    Element { filling: true, ..heart(20.0, 12.0, 240.0, 230.0) },
                    centered(number(92.0, 50.0, 68.0, 180.0, 82.0)),
                    centered(label(24.0, 70.0, 148.0, 140.0, 30.0)),
                ],
            ),
            PresetStyle::Counter => (
                330,
                160,
                vec![
                    Element { rolling: true, ..number(140.0, 20.0, 14.0, 210.0, 132.0) },
                    label(30.0, 236.0, 96.0, 90.0, 36.0),
                ],
            ),
            PresetStyle::Monitor => (
                620,
                200,
                vec![
                    Element {
                        chart: ChartStyle::Ecg,
                        seconds: 5,
                        stroke: 4.0,
                        grid: true,
                        ..accent(place(Trace, 16.0, 16.0, 410.0, 168.0))
                    },
                    centered(number(116.0, 436.0, 34.0, 170.0, 100.0)),
                    centered(label(26.0, 436.0, 138.0, 170.0, 32.0)),
                ],
            ),
            PresetStyle::Ripple => (
                300,
                300,
                vec![
                    Element { stroke: 8.0, count: 3, ..accent(place(Ripple, 6.0, 6.0, 288.0, 288.0)) },
                    centered(number(104.0, 60.0, 92.0, 180.0, 92.0)),
                    centered(label(24.0, 70.0, 186.0, 160.0, 30.0)),
                ],
            ),
            PresetStyle::Lamps => (
                440,
                150,
                vec![
                    number(100.0, 22.0, 12.0, 170.0, 88.0),
                    label(26.0, 190.0, 58.0, 220.0, 34.0),
                    Element { segments: 20, radius: 3.0, ..accent(place(Bar, 22.0, 106.0, 396.0, 26.0)) },
                ],
            ),
            PresetStyle::Hearts => (
                300,
                260,
                vec![
                    Element {
                        shape: Shape::Heart,
                        size: 30.0,
                        count: 14,
                        ..accent(place(Particles, 10.0, 6.0, 280.0, 248.0))
                    },
                    centered(number(128.0, 30.0, 66.0, 240.0, 112.0)),
                    centered(label(28.0, 60.0, 180.0, 180.0, 34.0)),
                ],
            ),
            PresetStyle::Card => (
                400,
                200,
                vec![
                    Element { opacity: 22, shadow: false, ..heart(212.0, 14.0, 180.0, 172.0) },
                    label(26.0, 28.0, 22.0, 220.0, 34.0),
                    number(120.0, 26.0, 60.0, 200.0, 106.0),
                    Element {
                        opacity: 85,
                        align: Align::Right,
                        ..text("{zone_name}", 24.0, 220.0, 148.0, 152.0, 32.0)
                    },
                ],
            ),
        };

        elements.retain(|element| element.kind != ElementKind::Text || !element.text.is_empty());
        let background = self.background.clone();
        Layout { width, height, background, elements }.fitted(self.width, self.height)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const STYLES: [PresetStyle; 14] = [
        PresetStyle::Pulse,
        PresetStyle::Minimal,
        PresetStyle::Trace,
        PresetStyle::Ring,
        PresetStyle::Zones,
        PresetStyle::Stats,
        PresetStyle::Speedo,
        PresetStyle::Filling,
        PresetStyle::Counter,
        PresetStyle::Monitor,
        PresetStyle::Ripple,
        PresetStyle::Lamps,
        PresetStyle::Hearts,
        PresetStyle::Card,
    ];

    #[test]
    fn presets_turn_into_valid_layouts_that_stay_on_their_canvas() {
        for style in STYLES {
            for (width, height) in [(0, 0), (1000, 200), (200, 1000), (16, 16), (300, 0), (0, 3840)] {
                let layout = Preset { style, width, height, ..Default::default() }.layout();
                layout.validate().unwrap();
                if width > 0 && height > 0 {
                    assert_eq!((layout.width, layout.height), (width, height));
                }
                for element in &layout.elements {
                    // Half a pixel of slack for tiny elements that were rounded up.
                    let fits = |at: f32, length: f32, room: u16| at >= 0.0 && at + length <= f32::from(room) + 0.5;
                    assert!(fits(element.x, element.w, layout.width), "{style:?} {width}x{height}");
                    assert!(fits(element.y, element.h, layout.height), "{style:?} {width}x{height}");
                }
            }
        }
    }

    /// Galleries draw previews without this crate, so they have a twin of it in `gallery-srv/public/js/look.js`.
    /// After a change here, run this test with `UPDATE_LOOKS=1` and bring the twin in step.
    #[test]
    fn the_examples_for_galleries_are_up_to_date() {
        let mut configs: Vec<_> = STYLES.iter().map(|style| json!({ "preset": { "style": style } })).collect();
        configs.extend([
            json!({ "preset": { "width": 1000, "height": 200, "outline": 10, "label": "", "zone_colors": true } }),
            json!({ "preset": { "style": "lamps", "height": 333, "background_color": "#123456", "background_opacity": 70 } }),
            json!({ "preset": { "heart_animations": [{ "effect": "spin", "stages": [{ "from": 90, "duration_ms": 500 }] }] } }),
            json!({ "mode": "custom", "animate": false }),
            json!({ "mode": "custom", "layout": { "width": 300, "background": { "kind": "linear" }, "elements": [
                {},
                { "kind": "ring", "gradient": { "kind": "radial" }, "condition": { "kind": "zone", "from": 3 } },
                { "animations": [{ "effect": "custom", "frames": [{ "at": 50, "scale": 120 }] }] },
            ] } }),
        ]);
        let examples = configs.into_iter().map(|config| {
            let parsed: WidgetConfig = serde_json::from_value(config.clone()).unwrap();
            parsed.validate().unwrap();
            json!({ "config": config, "resolved": parsed.resolve(Zones::default()) })
        });
        let wanted = format!("[\n{}\n]\n", examples.map(|one| one.to_string()).collect::<Vec<_>>().join(",\n"));
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../gallery-srv/test/looks.json");
        if std::env::var_os("UPDATE_LOOKS").is_some() {
            std::fs::write(path, &wanted).unwrap();
        }
        assert!(
            std::fs::read_to_string(path).unwrap_or_default() == wanted,
            "gallery-srv/test/looks.json is out of date"
        );
    }

    #[test]
    fn one_side_is_enough_to_resize_a_preset() {
        let layout = Preset { width: 840, ..Default::default() }.layout();
        assert_eq!((layout.width, layout.height), (840, 320));
        assert_eq!(layout.elements[0].w, 208.0);
    }

    #[test]
    fn a_heart_can_be_a_picture() {
        let url = format!("{PICTURE_PATH}{}", "a1".repeat(16));
        let preset = Preset { heart_image: url.clone(), ..Default::default() };
        preset.validate().unwrap();
        assert_eq!(preset.layout().elements[0].url, url);
    }

    #[test]
    fn an_empty_label_leaves_no_element_behind() {
        let layout = Preset { label: String::new(), ..Default::default() }.layout();
        assert_eq!(layout.elements.len(), 2);
    }

    #[test]
    fn a_partial_config_is_filled_in_with_defaults() {
        let config: WidgetConfig = serde_json::from_str(r#"{"mode":"custom"}"#).unwrap();
        assert_eq!(config.mode, WidgetMode::Custom);
        assert_eq!(config.stale_after_s, 15);
        config.validate().unwrap();
    }

    #[test]
    fn backgrounds_from_earlier_versions_survive() {
        let old = r##"{"preset":{"background_color":"#123456","background_opacity":70}}"##;
        let config: WidgetConfig = serde_json::from_str(old).unwrap();
        let background = config.preset.layout().background;
        assert_eq!((background.kind, background.opacity), (BackgroundKind::Solid, 70));
        assert_eq!(background.colors[0], "#123456");
        let again: WidgetConfig = serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert_eq!(again, config);
        let old = r##"{"preset":{"background_color":"#123456","background_opacity":0}}"##;
        let config: WidgetConfig = serde_json::from_str(old).unwrap();
        assert_eq!(config.preset.background.kind, BackgroundKind::None);
    }

    #[test]
    fn conditions_compare_readings() {
        let reading = |bpm, zone| Reading { bpm, zone, battery: Some(10), ..Default::default() };
        let check = |kind, from, to, invert, reading: Option<&Reading>| {
            Condition { kind, from, to, invert }.holds(reading, 200)
        };
        use ConditionKind::*;
        assert!(check(Zone, 4, 5, false, Some(&reading(180, 5))));
        assert!(!check(Zone, 4, 5, true, Some(&reading(180, 5))));
        assert!(!check(Zone, 4, 5, true, None), "nothing to turn around without a reading");
        assert!(check(Measuring, 0, 0, true, None));
        assert!(check(Percent, 50, 60, false, Some(&reading(100, 1))));
        assert!(check(Battery, 0, 20, false, Some(&reading(100, 1))));
        assert!(!check(Hrv, 0, 500, false, Some(&reading(100, 1))));
    }

    #[test]
    fn hostile_elements_are_refused() {
        let check = |element: Element| Layout { elements: vec![element], ..Default::default() }.validate();
        assert!(check(Element::default()).is_ok());
        assert!(check(Element { x: f32::NAN, ..Default::default() }).is_err());
        assert!(check(Element { font: "x\"; }".into(), ..Default::default() }).is_err());
        assert!(check(Element { url: "javascript:alert(1)".into(), ..Default::default() }).is_err());
        assert!(check(Element { url: "/i/../api/widgets".into(), ..Default::default() }).is_err());
        assert!(check(Element { animations: vec![Animation::default(); 5], ..Default::default() }).is_err());
        assert!(check(Element { max: 30, ..Default::default() }).is_err());
    }

    #[test]
    fn code_widgets_keep_a_drawable_fallback() {
        let config = WidgetConfig { mode: WidgetMode::Code, ..Default::default() };
        let resolved = config.resolve(Zones::default());
        assert!(resolved.code.is_some());
        assert!(!resolved.layout.elements.is_empty());
    }
}
