//! The looks of the "Heart rate" key, expressed as layouts.

use hrm_protocol::{Animation, Element, ElementKind, Layout, Reading, Zones};

use crate::render::KEY;
use crate::settings::{Face, HeartRateSettings, Shown, color_or};

/// How a key looks right now. `shown` can differ from the settings after a press.
pub fn face(settings: &HeartRateSettings, shown: Shown) -> Layout {
    let (value, name) = match shown {
        Shown::Bpm => ("{bpm}", "BPM"),
        Shown::Min => ("{min}", "Lowest"),
        Shown::Avg => ("{avg}", "Average"),
        Shown::Max => ("{max}", "Highest"),
        Shown::Percent => ("{percent}%", "of max"),
        Shown::Zone => ("{zone}", "{zone_name}"),
    };
    // A custom label belongs to the value it was written for, not to the ones reached by pressing.
    let label = if settings.label.is_empty() || shown != settings.shown { name } else { &settings.label };
    let label = if settings.show_label { label } else { "" };

    // On a zone-colored background, an accent in the same color would be invisible.
    let zone_accent = settings.zone_accent && !settings.zone_background;
    let accent = |kind, x, y, w, h| Element {
        kind,
        x,
        y,
        w,
        h,
        color: color_or(&settings.accent_color, "#e8344e").to_owned(),
        zone_color: zone_accent,
        min: settings.gauge_min,
        max: if settings.gauge_max > settings.gauge_min { settings.gauge_max } else { 0 },
        seconds: settings.trace_seconds.clamp(5, 300),
        ..Default::default()
    };
    let text = |content: &str, size: f32, y: f32, h: f32| Element {
        text: content.to_owned(),
        size,
        x: 4.0,
        y,
        w: KEY as f32 - 8.0,
        h,
        color: color_or(&settings.text_color, "#ffffff").to_owned(),
        ..Default::default()
    };
    let number = |size: f32, y: f32, h: f32| Element {
        weight: settings.weight.clamp(100, 900),
        stretch: settings.stretch.clamp(62, 125),
        ..text(value, size * settings.number_size.clamp(20.0, 300.0) / 100.0, y, h)
    };
    let caption = |size: f32, y: f32| text(label, size * settings.label_size.clamp(20.0, 300.0) / 100.0, y, 26.0);
    let thick = settings.thickness.clamp(10.0, 400.0) / 100.0;

    use ElementKind::{Bar, Heart, Ring, Trace};
    let elements = match settings.face {
        Face::Heart => vec![
            Element { animations: vec![Animation::default()], ..accent(Heart, 50.0, 12.0, 44.0, 42.0) },
            number(62.0, 58.0, 52.0),
            caption(20.0, 112.0),
        ],
        Face::Number => vec![number(88.0, 26.0, 74.0), caption(24.0, 106.0)],
        Face::Ring => vec![
            Element { stroke: 12.0 * thick, ..accent(Ring, 8.0, 8.0, 128.0, 128.0) },
            number(56.0, 44.0, 48.0),
            caption(18.0, 92.0),
        ],
        Face::Trace => vec![
            number(56.0, 8.0, 52.0),
            Element { stroke: 4.0 * thick, ..accent(Trace, 6.0, 64.0, 132.0, 48.0) },
            caption(18.0, 114.0),
        ],
        Face::Bar => vec![
            number(74.0, 16.0, 64.0),
            caption(20.0, 80.0),
            Element { radius: 40.0, ..accent(Bar, 12.0, 118.0 - 6.0 * (thick - 1.0), 120.0, 12.0 * thick) },
        ],
        Face::Zones => vec![
            number(74.0, 16.0, 64.0),
            caption(20.0, 80.0),
            Element {
                radius: 40.0,
                ..accent(ElementKind::Zones, 12.0, 118.0 - 6.0 * (thick - 1.0), 120.0, 12.0 * thick)
            },
        ],
    };
    Layout { width: KEY as u16, height: KEY as u16, elements, ..Default::default() }
}

/// A key with only a message on it.
pub fn message(text: &str, color: &str) -> Layout {
    let lines: Vec<&str> = text.lines().take(4).collect();
    let height = 26.0;
    let top = (KEY as f32 - height * lines.len() as f32) / 2.0;
    let elements = lines
        .iter()
        .enumerate()
        .map(|(row, line)| Element {
            text: (*line).to_owned(),
            size: 21.0,
            stretch: 80,
            color: color_or(color, "#ffffff").to_owned(),
            x: 2.0,
            y: top + row as f32 * height,
            w: KEY as f32 - 4.0,
            h: height,
            ..Default::default()
        })
        .collect();
    Layout { width: KEY as u16, height: KEY as u16, elements, ..Default::default() }
}

pub fn background(settings: &HeartRateSettings, zones: &Zones, reading: Option<&Reading>) -> String {
    match reading {
        Some(reading) if settings.zone_background => zones.color(reading.zone).to_owned(),
        _ => color_or(&settings.background_color, "#1d1722").to_owned(),
    }
}
