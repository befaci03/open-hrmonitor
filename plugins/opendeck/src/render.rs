//! Draws layouts to PNG. This is the Rust twin of web/assets/widget-view.js: keep them in step.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use hrm_protocol::{Align, ChartStyle, Element, ElementKind, Layout, Reading, Zones};
use resvg::{tiny_skia, usvg};

use crate::feed::Point;
use crate::motion::{self, Clock, EPOCH};

/// Keys are drawn at twice the size of a classic Stream Deck key, like OpenDeck does.
pub const KEY: u32 = 144;
const HEART: &str =
    "M50 94C20 70 2 51 2 30 2 14 14 3 28 3c10 0 18 5 22 14C54 8 62 3 72 3c14 0 26 11 26 27 0 21-18 40-48 64Z";
const TRACE_GAP: Duration = Duration::from_secs(120);

/// Loads on first use, since scanning the installed fonts takes a moment.
static FONTS: LazyLock<usvg::FontdbResolver> = LazyLock::new(|| {
    usvg::FontdbResolver::new(|| {
        let mut fonts = usvg::fontdb::Database::new();
        fonts.load_system_fonts();
        fonts.load_font_source(usvg::fontdb::Source::Binary(Arc::new(include_bytes!("../assets/archivo.ttf"))));
        fonts
    })
});

fn parse(svg: &str) -> Result<usvg::Tree, usvg::Error> {
    let resolvers = usvg::Resolvers {
        // Pictures may only come from inside the layout, never from this computer's disk.
        image_href: usvg::ImageHrefResolver { resolve_string: Box::new(|_, _, _| None), ..Default::default() },
        font: &*FONTS,
    };
    usvg::Tree::from_str(svg, &usvg::Options::default(), &resolvers)
}

/// What the elements of a layout get to work with.
pub struct Scene<'a> {
    pub zones: &'a Zones,
    pub reading: Option<&'a Reading>,
    pub points: &'a [Point],
    /// The right edge of charts. Lags behind the clock a little, to save redraws.
    pub now: Instant,
    pub clock: &'a Clock<'a>,
}

/// A key image: a background with a layout scaled onto it.
pub struct Picture<'a> {
    pub background: &'a str,
    pub layout: &'a Layout,
    /// Fill the whole key and crop, instead of showing all of the layout.
    pub cover: bool,
    pub zoom: f32,
}

pub fn svg(picture: &Picture, scene: &Scene) -> String {
    let key = KEY as f32;
    let (width, height) = (f32::from(picture.layout.width), f32::from(picture.layout.height));
    let (fit_x, fit_y) = (key / width, key / height);
    let scale = if picture.cover { fit_x.max(fit_y) } else { fit_x.min(fit_y) } * picture.zoom;
    let mut out = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{KEY}" height="{KEY}" viewBox="0 0 {KEY} {KEY}"><defs><filter id="shadow" x="-30%" y="-30%" width="160%" height="160%"><feDropShadow dx="0" dy="2" stdDeviation="4" flood-color="#000000" flood-opacity="0.6"/></filter></defs><rect width="{KEY}" height="{KEY}" fill="{}"/><g transform="translate({} {}) scale({scale})">"##,
        picture.background,
        (key - width * scale) / 2.0,
        (key - height * scale) / 2.0,
    );
    for element in &picture.layout.elements {
        draw(&mut out, element, scene).expect("writing to a string cannot fail");
    }
    out.push_str("</g></svg>");
    out
}

/// Rasterize an SVG into the `data:` URL that OpenDeck expects.
pub fn png_url(svg: &str) -> Option<String> {
    let tree = parse(svg).inspect_err(|error| log::error!("cannot draw key: {error}")).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(KEY, KEY)?;
    resvg::render(&tree, tiny_skia::Transform::identity(), &mut pixmap.as_mut());
    let png = pixmap.encode_png().ok()?;
    Some(format!("data:image/png;base64,{}", BASE64_STANDARD.encode(png)))
}

fn draw(out: &mut String, element: &Element, scene: &Scene) -> std::fmt::Result {
    let Element { x, y, w, h, rotation, stroke, .. } = *element;
    let color = match scene.reading {
        Some(reading) if element.zone_color => scene.zones.color(reading.zone),
        _ => &element.color,
    };
    let opacity = f32::from(element.opacity) / 100.0;
    let shadow = if element.shadow { r#" filter="url(#shadow)""# } else { "" };
    let (cx, cy) = (w / 2.0, h / 2.0);
    write!(out, r#"<g opacity="{opacity}" transform="translate({x} {y}) rotate({rotation} {cx} {cy})"{shadow}>"#)?;
    for animation in &element.animations {
        let pose = motion::pose(animation, element, scene.clock);
        write!(
            out,
            r#"<g opacity="{:.2}" transform="translate({:.1} {:.1}) rotate({:.1}) skewX({:.1}) scale({:.3}) translate(-{cx} -{cy})">"#,
            pose.opacity,
            cx + pose.x,
            cy + pose.y,
            pose.rotate,
            pose.skew,
            pose.scale,
        )?;
    }

    let radius = element.radius.min(cx).min(cy);
    let max = if element.max == 0 { scene.zones.max_hr } else { element.max };
    let fraction = scene.reading.map_or(0.0, |reading| {
        let span = (f32::from(max) - f32::from(element.min)).max(1.0);
        ((f32::from(reading.bpm) - f32::from(element.min)) / span).clamp(0.0, 1.0)
    });

    match element.kind {
        ElementKind::Text => {
            let (anchor, at) = match element.align {
                Align::Left => ("start", 0.0),
                Align::Center => ("middle", cx),
                Align::Right => ("end", w),
            };
            let Element { size, weight, stretch, .. } = *element;
            write!(
                out,
                r#"<text x="{at}" y="{}" text-anchor="{anchor}" font-family="'{}', Archivo, sans-serif" font-size="{size}" font-weight="{weight}" style="font-variation-settings: 'wght' {weight}, 'wdth' {stretch}; font-variant-numeric: tabular-nums lining-nums" fill="{color}">{}</text>"#,
                cy + size * 0.343,
                element.font,
                escape(&fill_text(&element.text, scene)),
            )?;
        }
        ElementKind::Heart if element.url.is_empty() => {
            write!(out, r#"<path d="{HEART}" transform="scale({} {})" fill="{color}"/>"#, w / 100.0, h / 96.0)?;
        }
        ElementKind::Box => {
            write!(out, r#"<rect width="{w}" height="{h}" rx="{radius}" fill="{color}"/>"#)?;
        }
        // The server sends uploads along. Linked pictures would mean downloading things for a key.
        ElementKind::Image | ElementKind::Heart if element.url.starts_with("data:image/") => {
            let id = format!("clip{}", out.len());
            write!(
                out,
                r##"<clipPath id="{id}"><rect width="{w}" height="{h}" rx="{radius}"/></clipPath><image width="{w}" height="{h}" clip-path="url(#{id})" href="{}"/>"##,
                escape(&element.url),
            )?;
        }
        ElementKind::Image | ElementKind::Heart => {}
        ElementKind::Ring => {
            let r = ((w.min(h) - stroke) / 2.0).max(1.0);
            let round = std::f32::consts::TAU * r;
            let mut arc = |part: f32, opacity: f32| {
                write!(
                    out,
                    r#"<circle cx="{cx}" cy="{cy}" r="{r}" fill="none" stroke="{color}" stroke-width="{stroke}" stroke-linecap="round" stroke-dasharray="{} {round}" transform="rotate(135 {cx} {cy})" opacity="{opacity}"/>"#,
                    round * 0.75 * part,
                )
            };
            arc(1.0, 0.22)?;
            if fraction > 0.0 {
                arc(fraction, 1.0)?;
            }
        }
        ElementKind::Bar => {
            write!(out, r#"<rect width="{w}" height="{h}" rx="{radius}" fill="{color}" opacity="0.22"/>"#)?;
            let (top, fill_w, fill_h) =
                if h > w { (h * (1.0 - fraction), w, h * fraction) } else { (0.0, w * fraction, h) };
            if fraction > 0.0 {
                write!(out, r#"<rect y="{top}" width="{fill_w}" height="{fill_h}" rx="{radius}" fill="{color}"/>"#)?;
            }
        }
        ElementKind::Zones => {
            let gap = (w / 40.0).min(6.0);
            let width = (w - gap * 4.0) / 5.0;
            let radius = element.radius.min(width / 2.0).min(cy);
            for (index, color) in scene.zones.colors.iter().enumerate() {
                let lit = scene.reading.is_some_and(|reading| usize::from(reading.zone) == index + 1);
                let left = index as f32 * (width + gap);
                let opacity = if lit { 1.0 } else { 0.28 };
                write!(
                    out,
                    r#"<rect x="{left}" width="{width}" height="{h}" rx="{radius}" fill="{color}" opacity="{opacity}"/>"#
                )?;
            }
        }
        ElementKind::Trace => draw_trace(out, element, scene, color)?,
    }
    out.push_str(&"</g>".repeat(element.animations.len() + 1));
    Ok(())
}

fn draw_trace(out: &mut String, element: &Element, scene: &Scene, color: &str) -> std::fmt::Result {
    let Element { w, h, stroke, size, chart, .. } = *element;
    let labels = element.labels && chart != ChartStyle::Ecg;
    let left = if labels { size * 2.0 } else { 0.0 };
    let width = (w - left).max(1.0);
    let margin = stroke * 1.3;

    if element.grid {
        write!(
            out,
            r#"<path fill="none" stroke="{color}" opacity="0.25" stroke-width="{}" d=""#,
            (stroke / 4.0).max(1.0)
        )?;
        for row in 0..=4 {
            write!(out, "M{left} {}h{width}", h * row as f32 / 4.0)?;
        }
        for column in 0..=6 {
            write!(out, "M{} 0v{h}", left + width * column as f32 / 6.0)?;
        }
        out.push_str(r#""/>"#);
    }
    if scene.reading.is_none() {
        return Ok(());
    }

    let span = f32::from(element.seconds);
    let age = |at: Instant| scene.now.saturating_duration_since(at).as_secs_f32();
    let visible: Vec<_> = scene.points.iter().filter(|point| age(point.at) <= span).collect();
    let (low, high) = chart_range(element, &visible, scene.zones);
    let y = |bpm: f32| {
        let inside = margin + (1.0 - (bpm - low) / (high - low)) * (h - 2.0 * margin);
        inside.min(h - margin).max(margin)
    };
    let x = |age: f32| left + margin + (1.0 - age / span) * (width - 2.0 * margin);

    if labels && !visible.is_empty() {
        for (value, top) in [(high, size * 0.75), (low, h - size * 0.05)] {
            write!(
                out,
                r#"<text x="{}" y="{top}" text-anchor="end" opacity="0.8" font-family="'{}', Archivo, sans-serif" font-size="{size}" font-weight="600" style="font-variation-settings: 'wght' 600" fill="{color}">{}</text>"#,
                left - size * 0.4,
                element.font,
                value.round(),
            )?;
        }
    }

    let runs: Vec<Vec<(f32, f32)>> = match chart {
        ChartStyle::Bars => {
            let wide = stroke.max(1.0);
            for (at, bpm) in bars(&visible, scene.now, span, width, wide) {
                let top = y(bpm).min(h - 2.0);
                let color =
                    if element.zone_color { scene.zones.color(scene.zones.zone(bpm.round() as u16)) } else { color };
                write!(
                    out,
                    r#"<rect x="{:.1}" y="{top:.1}" width="{wide}" height="{:.1}" rx="{}" fill="{color}"/>"#,
                    left + at,
                    h - top,
                    element.radius.min(wide / 2.0),
                )?;
            }
            return Ok(());
        }
        ChartStyle::Ecg => {
            let (middle, tall) = (h * 0.7, h * 0.7 - margin);
            vec![
                ecg(scene.points, scene.now, span)
                    .into_iter()
                    .map(|(age, volt)| (x(age), middle - volt * tall))
                    .collect(),
            ]
        }
        ChartStyle::Line | ChartStyle::Area => visible
            .chunk_by(|a, b| b.at.saturating_duration_since(a.at) <= TRACE_GAP)
            .map(|run| run.iter().map(|point| (x(age(point.at)), y(f32::from(point.bpm)))).collect())
            .collect(),
    };

    let mut line = String::new();
    let mut area = String::new();
    for run in &runs {
        let mut path = String::new();
        for (index, (x, y)) in run.iter().enumerate() {
            write!(path, "{}{x:.1} {y:.1}", if index == 0 { 'M' } else { 'L' })?;
        }
        if let (ChartStyle::Area, Some(first), Some(last)) = (chart, run.first(), run.last()) {
            write!(area, "{path}L{:.1} {h}L{:.1} {h}Z", last.0, first.0)?;
        }
        line.push_str(&path);
    }
    if !area.is_empty() {
        write!(out, r#"<path d="{area}" fill="{color}" opacity="0.25"/>"#)?;
    }
    if let Some((x, y)) = runs.last().and_then(|run| run.last()) {
        write!(
            out,
            r#"<path d="{line}" fill="none" stroke="{color}" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round"/><circle cx="{x:.1}" cy="{y:.1}" r="{margin}" fill="{color}"/>"#,
        )?;
    }
    Ok(())
}

/// Lowest and highest heart rate a chart has room for.
fn chart_range(element: &Element, points: &[&Point], zones: &Zones) -> (f32, f32) {
    if element.fixed_range {
        let high = if element.max == 0 { zones.max_hr } else { element.max };
        return (f32::from(element.min), f32::from(high.max(element.min + 1)));
    }
    let (Some(low), Some(high)) =
        (points.iter().map(|point| point.bpm).min(), points.iter().map(|point| point.bpm).max())
    else {
        return (0.0, 1.0);
    };
    // Do not blow up a resting heart's tiny variations into a mountain range.
    let spare = (24.0 - f32::from(high - low)).max(0.0) / 2.0;
    (f32::from(low) - spare, f32::from(high) + spare)
}

/// Average readings per bar, as (left edge, heart rate). Bars belong to fixed stretches of time, so
/// they step instead of wobble.
fn bars(points: &[&Point], now: Instant, span: f32, width: f32, wide: f32) -> Vec<(f32, f32)> {
    let slot = wide * 1.5;
    let count = (width / slot).floor().max(1.0);
    let length = span / count;
    // Readings can be older than the epoch, hence the signed arithmetic.
    let now_s = now.saturating_duration_since(*EPOCH).as_secs_f32();
    let latest = (now_s / length).floor();
    let mut sums = BTreeMap::<i64, (f32, f32)>::new();
    for point in points {
        let taken = now_s - now.saturating_duration_since(point.at).as_secs_f32();
        let bucket = latest - (taken / length).floor();
        if bucket < count {
            let sum = sums.entry(bucket as i64).or_default();
            *sum = (sum.0 + f32::from(point.bpm), sum.1 + 1.0);
        }
    }
    sums.into_iter().map(|(bucket, (sum, readings))| (width - bucket as f32 * slot - wide, sum / readings)).collect()
}

/// One heartbeat as (part of the beat, height). For looks only, not taken from a real ECG.
const ECG: [(f64, f32); 13] = [
    (0.0, 0.0),
    (0.1, 0.0),
    (0.16, 0.12),
    (0.22, 0.0),
    (0.27, 0.0),
    (0.29, -0.1),
    (0.32, 1.0),
    (0.355, -0.28),
    (0.38, 0.0),
    (0.5, 0.03),
    (0.6, 0.22),
    (0.7, 0.0),
    (1.0, 0.0),
];

fn volt_at(phase: f64) -> f32 {
    let next = ECG.iter().position(|(at, _)| *at > phase).unwrap_or(0);
    if next == 0 {
        return 0.0;
    }
    let ((from, low), (to, high)) = (ECG[next - 1], ECG[next]);
    low + ((phase - from) / (to - from)) as f32 * (high - low)
}

/// As many beats as the heart rate says there were, as (age in seconds, height).
fn ecg(points: &[Point], now: Instant, span: f32) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    let age = |at: Instant| now.saturating_duration_since(at).as_secs_f64();
    for (index, point) in points.iter().enumerate() {
        let taken = age(point.at);
        let from = taken.min(span.into());
        let to = points.get(index + 1).map_or(0.0, |next| age(next.at));
        if to >= from {
            continue;
        }
        let beat_s = 60.0 / f64::from(point.bpm.max(1));
        let beats_at = |age: f64| point.beats + (taken - age) / beat_s;
        let (first, last) = (beats_at(from), beats_at(to));
        out.push((from as f32, volt_at(first.fract())));
        for beat in first as u64..=last as u64 {
            for (at, volt) in ECG {
                let beats = beat as f64 + at;
                if beats > first && beats < last {
                    out.push(((taken - (beats - point.beats) * beat_s) as f32, volt));
                }
            }
        }
        if index + 1 == points.len() {
            out.push((to as f32, volt_at(last.fract())));
        }
    }
    out
}

fn fill_text(template: &str, scene: &Scene) -> String {
    let value = |pick: fn(&Reading, &Zones) -> String| {
        scene.reading.map_or_else(|| "--".into(), |reading| pick(reading, scene.zones))
    };
    template
        .replace("{bpm}", &value(|reading, _| reading.bpm.to_string()))
        .replace("{min}", &value(|reading, _| reading.min.to_string()))
        .replace("{avg}", &value(|reading, _| reading.avg.to_string()))
        .replace("{max}", &value(|reading, _| reading.max.to_string()))
        .replace("{percent}", &value(|reading, zones| percent(reading, zones).to_string()))
        .replace("{zone}", &value(|reading, _| reading.zone.to_string()))
        .replace("{zone_name}", &value(|reading, zones| zones.name(reading.zone).to_owned()))
}

pub fn percent(reading: &Reading, zones: &Zones) -> u32 {
    let max = u32::from(zones.max_hr.max(1));
    (u32::from(reading.bpm) * 100 + max / 2) / max
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, VecDeque};

    use hrm_protocol::{Preset, PresetStyle};

    use super::*;

    fn reading() -> Reading {
        Reading {
            bpm: 128,
            zone: 2,
            alert: None,
            age_ms: 0,
            device_id: 1,
            min: 87,
            avg: 114,
            max: 151,
            hrv: Some(42),
            battery: Some(80),
        }
    }

    /// Number of pixels that are not plain background.
    fn ink(layout: &Layout, reading: Option<&Reading>) -> usize {
        let now = Instant::now();
        let mut points = VecDeque::new();
        for age in (0..60u16).rev() {
            Point::push(&mut points, now.checked_sub(Duration::from_secs(age.into())).unwrap(), 120 + age % 9);
        }
        let events = HashMap::new();
        let clock = Clock { now, pulse: None, last_beat: now, events: &events, running: false };
        let scene = Scene { zones: &Zones::default(), reading, points: points.make_contiguous(), now, clock: &clock };
        let svg = svg(&Picture { background: "#000000", layout, cover: false, zoom: 1.0 }, &scene);
        let tree = parse(&svg).unwrap();
        let mut pixmap = tiny_skia::Pixmap::new(KEY, KEY).unwrap();
        resvg::render(&tree, tiny_skia::Transform::identity(), &mut pixmap.as_mut());
        pixmap.pixels().iter().filter(|pixel| pixel.red() > 40 || pixel.green() > 40 || pixel.blue() > 40).count()
    }

    #[test]
    fn every_preset_draws_something() {
        use PresetStyle::*;
        for style in [Pulse, Minimal, Trace, Ring, Zones, Stats] {
            let layout = Preset { style, ..Default::default() }.layout();
            assert!(ink(&layout, Some(&reading())) > 500, "{style:?} is blank");
            assert!(ink(&layout, None) > 20, "{style:?} is blank when offline");
        }
    }

    #[test]
    fn every_chart_style_draws_something() {
        use ChartStyle::*;
        for chart in [Line, Area, Bars, Ecg] {
            let element = Element {
                kind: ElementKind::Trace,
                w: 144.0,
                h: 144.0,
                size: 14.0,
                chart,
                seconds: 6,
                ..Default::default()
            };
            let layout = |element: &Element| Layout { width: 144, height: 144, elements: vec![element.clone()] };
            let plain = ink(&layout(&element), Some(&reading()));
            assert!(plain > 200, "{chart:?} is blank");
            let grid = Element { grid: true, ..element.clone() };
            assert!(ink(&layout(&grid), Some(&reading())) > plain, "{chart:?} has no grid");
            let labels = Element { labels: true, fixed_range: true, ..element };
            assert!(ink(&layout(&labels), Some(&reading())) > 200, "{chart:?} is blank with numbers");
        }
    }

    #[test]
    fn a_heart_monitor_shows_one_spike_per_beat() {
        let now = Instant::now();
        let mut points = VecDeque::new();
        for age in (0..=20u64).rev() {
            Point::push(&mut points, now.checked_sub(Duration::from_secs(age)).unwrap(), 120);
        }
        let line = ecg(points.make_contiguous(), now, 10.0);
        assert!(line.is_sorted_by(|a, b| a.0 >= b.0), "time runs backwards");
        assert_eq!(line.iter().filter(|(_, volt)| *volt == 1.0).count(), 20);
    }

    #[test]
    fn the_bundled_font_is_used_and_its_width_can_change() {
        let layout = |stretch| Layout {
            width: 144,
            height: 144,
            elements: vec![Element {
                text: "{bpm}".into(),
                w: 144.0,
                h: 144.0,
                size: 60.0,
                stretch,
                ..Default::default()
            }],
        };
        let (narrow, wide) = (ink(&layout(62), Some(&reading())), ink(&layout(125), Some(&reading())));
        assert!(narrow > 100 && wide > narrow * 5 / 4, "{narrow} {wide}");
    }

    #[test]
    fn text_cannot_break_out_of_the_markup() {
        let hostile =
            Element { text: "</text><rect width='999' height='999' fill='#fff'/>&".into(), ..Default::default() };
        let layout = Layout { elements: vec![hostile], ..Default::default() };
        let (now, events) = (Instant::now(), HashMap::new());
        let clock = Clock { now, pulse: None, last_beat: now, events: &events, running: false };
        let scene = Scene { zones: &Zones::default(), reading: None, points: &[], now, clock: &clock };
        let svg = svg(&Picture { background: "#000000", layout: &layout, cover: false, zoom: 1.0 }, &scene);
        assert_eq!(svg.matches("<rect").count(), 1);
        assert!(png_url(&svg).unwrap().starts_with("data:image/png;base64,"));
    }
}
