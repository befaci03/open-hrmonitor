//! What a widget looks like.
//!
//! Whatever the owner picks in the dashboard boils down to a [`Layout`]: a canvas with a list of
//! elements on it. Presets are turned into one here, on the server, so that the web page and the
//! OpenDeck plugin only need to know how to draw layouts and always agree with each other.

use serde::{Deserialize, Serialize};

use crate::animation::{Animation, MAX_ANIMATIONS};
use crate::{Zones, is_color};

pub const MAX_ELEMENTS: usize = 50;
/// Where the server hands out uploaded pictures. The rest of the path is their id.
pub const PICTURE_PATH: &str = "/i/";
pub const MAX_CODE: usize = 100_000;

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
    pub preset: Preset,
    pub layout: Layout,
    pub code: Code,
    pub animate: bool,
    pub hide_when_offline: bool,
    /// Readings older than this count as offline. Raise it for bands that sync late.
    pub stale_after_s: u32,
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
        }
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
    /// Drawn in order, so later elements sit on top.
    pub elements: Vec<Element>,
}

impl Default for Layout {
    fn default() -> Self {
        Self { width: 420, height: 160, elements: Vec::new() }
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
    pub shadow: bool,
    pub animations: Vec<Animation>,

    /// May contain `{bpm}`, `{min}`, `{avg}`, `{max}`, `{zone}`, `{zone_name}` and `{percent}`.
    pub text: String,
    pub font: String,
    pub size: f32,
    /// 100 (thin) to 900 (black).
    pub weight: u16,
    /// Letter width in percent, 62 (condensed) to 125 (expanded).
    pub stretch: u8,
    pub align: Align,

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
    /// Range in BPM. A `max` of zero stands for the owner's maximum heart rate.
    pub min: u16,
    pub max: u16,
    /// Address of a picture, either http(s) or an upload. Hearts show it in place of their shape.
    pub url: String,
}

impl Default for Element {
    fn default() -> Self {
        Self {
            kind: ElementKind::Text,
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 100.0,
            rotation: 0.0,
            opacity: 100,
            color: "#ffffff".into(),
            zone_color: false,
            shadow: false,
            animations: Vec::new(),
            text: String::new(),
            font: "Archivo".into(),
            size: 32.0,
            weight: 600,
            stretch: 100,
            align: Align::Center,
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

/// Whether this is empty, a web address or an upload.
fn is_picture(url: &str) -> bool {
    let uploaded = |id: &str| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit());
    url.is_empty()
        || url.strip_prefix(PICTURE_PATH).is_some_and(uploaded)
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
        if !is_color(&self.color) {
            return Err("Colors must look like #1a2b3c.");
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
        self.elements.iter().try_for_each(Element::validate).map_err(Into::into)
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
            for length in [&mut element.w, &mut element.h, &mut element.size, &mut element.stroke, &mut element.radius]
            {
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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preset {
    pub style: PresetStyle,
    pub text_color: String,
    pub accent_color: String,
    pub background_color: String,
    /// 0 is fully transparent, 100 is solid.
    pub background_opacity: u8,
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
            background_color: "#1d1722".into(),
            background_opacity: 0,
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
        if ![&self.text_color, &self.accent_color, &self.background_color].iter().all(|c| is_color(c)) {
            return Err("Colors must look like #1a2b3c.".into());
        }
        if self.background_opacity > 100 {
            return Err("Background opacity must be between 0 and 100.".into());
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
            shadow: self.shadow,
            ..element
        };
        let text = |text: &str, size: f32, x: f32, y: f32, w: f32, h: f32| Element {
            text: text.into(),
            size,
            color: self.text_color.clone(),
            shadow: self.shadow,
            align: Align::Left,
            ..place(ElementKind::Text, x, y, w, h)
        };
        let number = |size, x, y, w, h| Element { weight: 800, stretch: 75, ..text("{bpm}", size, x, y, w, h) };
        let label = |size, x, y, w, h| text(&self.label, size, x, y, w, h);
        let heart = |x, y, w, h| Element {
            url: self.heart_image.clone(),
            animations: self.heart_animations.clone(),
            ..accent(place(Heart, x, y, w, h))
        };
        let centered = |element: Element| Element { align: Align::Center, ..element };

        use ElementKind::{Heart, Ring, Trace};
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
        };

        elements.retain(|element| element.kind != ElementKind::Text || !element.text.is_empty());
        let mut layout = Layout { width, height, elements }.fitted(self.width, self.height);
        if self.background_opacity > 0 {
            let (width, height) = (f32::from(layout.width), f32::from(layout.height));
            let background = Element {
                color: self.background_color.clone(),
                opacity: self.background_opacity,
                radius: width.min(height) / 6.0,
                ..place(ElementKind::Box, 0.0, 0.0, width, height)
            };
            layout.elements.insert(0, background);
        }
        layout
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLES: [PresetStyle; 6] = [
        PresetStyle::Pulse,
        PresetStyle::Minimal,
        PresetStyle::Trace,
        PresetStyle::Ring,
        PresetStyle::Zones,
        PresetStyle::Stats,
    ];

    #[test]
    fn presets_turn_into_valid_layouts_that_stay_on_their_canvas() {
        for style in STYLES {
            for (width, height) in [(0, 0), (1000, 200), (200, 1000), (16, 16), (300, 0), (0, 3840)] {
                let layout = Preset { style, background_opacity: 50, width, height, ..Default::default() }.layout();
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
