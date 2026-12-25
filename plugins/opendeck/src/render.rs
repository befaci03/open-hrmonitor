//! Draws layouts to PNG. This is the Rust twin of web/assets/widget-view.js: keep them in step.

use std::collections::BTreeMap;
use std::f32::consts::TAU;
use std::fmt::Write;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use hrm_protocol::{Align, ChartStyle, Element, ElementKind, Layout, Metric, Reading, Shape, Zones};
use resvg::{tiny_skia, usvg};

use crate::feed::Point;
use crate::motion::{self, Clock, EPOCH};
use crate::paint::{self, element_paint, shape_path};

/// Keys are drawn at twice the size of a classic Stream Deck key, like OpenDeck does.
pub const KEY: u32 = 144;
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
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{KEY}" height="{KEY}" viewBox="0 0 {KEY} {KEY}"><rect width="{KEY}" height="{KEY}" fill="{}"/><g transform="translate({} {}) scale({scale})">"##,
        picture.background,
        (key - width * scale) / 2.0,
        (key - height * scale) / 2.0,
    );
    let zone = scene.reading.map(|reading| scene.zones.color(reading.zone));
    paint::background(&mut out, picture.layout, zone, seconds(scene));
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

/// How often the heart has beaten so far. Moves on smoothly, so things can follow it.
fn beats(scene: &Scene) -> f64 {
    match scene.points.last() {
        Some(last) if scene.clock.running && scene.reading.is_some() => {
            let since = scene.clock.now.saturating_duration_since(last.at).as_secs_f64();
            last.beats + since * f64::from(last.bpm) / 60.0
        }
        _ => 0.0,
    }
}

/// Seconds since some fixed moment, for things that move all the time.
fn seconds(scene: &Scene) -> f32 {
    if scene.clock.running { scene.clock.now.saturating_duration_since(*EPOCH).as_secs_f32() } else { 0.0 }
}

fn is_heart_rate(metric: Metric) -> bool {
    !matches!(metric, Metric::Hrv | Metric::Battery)
}

fn end_of(element: &Element, zones: &Zones) -> f32 {
    f32::from(match element.max {
        0 if is_heart_rate(element.metric) => zones.max_hr,
        0 => 100,
        max => max,
    })
}

fn value_of(element: &Element, reading: &Reading) -> Option<u16> {
    match element.metric {
        Metric::Bpm => Some(reading.bpm),
        Metric::Min => Some(reading.min),
        Metric::Avg => Some(reading.avg),
        Metric::Max => Some(reading.max),
        Metric::Hrv => reading.hrv,
        Metric::Battery => reading.battery.map(u16::from),
    }
}

/// Whether an element is there at the moment.
pub fn is_shown(element: &Element, reading: Option<&Reading>, zones: &Zones) -> bool {
    !element.hidden && element.condition.holds(reading, zones.max_hr)
}

/// Whether an element changes without a new reading.
pub fn is_alive(element: &Element, reading: Option<&Reading>) -> bool {
    let shape = matches!(element.kind, ElementKind::Heart | ElementKind::Box);
    reading.is_some()
        && (matches!(element.kind, ElementKind::Ripple | ElementKind::Particles) || (shape && element.filling))
}

/// The same "random" numbers here and in browsers.
fn chance(seed: f64, salt: f64) -> f32 {
    ((seed * 127.1 + salt * 311.7).sin() * 43758.5453).rem_euclid(1.0) as f32
}

fn draw(out: &mut String, element: &Element, scene: &Scene) -> std::fmt::Result {
    if !is_shown(element, scene.reading, scene.zones) {
        return Ok(());
    }
    let Element { x, y, w, h, rotation, stroke, .. } = *element;
    let zone = scene.reading.filter(|_| element.zone_color).map(|reading| scene.zones.color(reading.zone));
    let opacity = f32::from(element.opacity) / 100.0;
    let (cx, cy) = (w / 2.0, h / 2.0);
    let mut shadow = String::new();
    if element.shadow {
        let id = format!("shadow{}", out.len());
        write!(
            out,
            r#"<filter id="{id}" x="-50%" y="-50%" width="200%" height="200%"><feDropShadow dx="{}" dy="{}" stdDeviation="{}" flood-color="{}" flood-opacity="{}"/></filter>"#,
            element.shadow_x,
            element.shadow_y,
            element.shadow_blur / 2.0,
            element.shadow_color,
            f32::from(element.shadow_opacity) / 100.0,
        )?;
        shadow = format!(r#" filter="url(#{id})""#);
    }
    write!(out, r#"<g opacity="{opacity}" transform="translate({x} {y}) rotate({rotation} {cx} {cy})"{shadow}>"#)?;
    for animation in &element.animations {
        let pose = motion::pose(animation, element, scene.clock);
        let filter = pose_filter(out, &pose)?;
        write!(
            out,
            r#"<g opacity="{:.2}" transform="translate({:.1} {:.1}) rotate({:.1}) skewX({:.1}) scale({:.3} {:.3}) translate(-{cx} -{cy})"{filter}>"#,
            pose.opacity,
            cx + pose.x,
            cy + pose.y,
            pose.rotate,
            pose.skew,
            pose.scale_x,
            pose.scale_y,
        )?;
    }

    let fill = element_paint(out, element, zone);
    let fill = fill.as_str();
    let radius = element.radius.min(cx).min(cy);
    let (min, max) = (f32::from(element.min), end_of(element, scene.zones));
    let part_of = |value: f32| ((value - min) / (max - min).max(1.0)).clamp(0.0, 1.0);
    let fraction =
        scene.reading.and_then(|reading| value_of(element, reading)).map_or(0.0, |value| part_of(value.into()));
    let track = f32::from(element.track) / 100.0;

    match element.kind {
        ElementKind::Text => {
            let (anchor, at) = match element.align {
                Align::Left => ("start", 0.0),
                Align::Center => ("middle", cx),
                Align::Right => ("end", w),
            };
            let Element { size, weight, stretch, spacing, .. } = *element;
            write!(
                out,
                r#"<text x="{at}" y="{}" text-anchor="{anchor}" font-family="'{}', Archivo, sans-serif" font-size="{size}" font-weight="{weight}" letter-spacing="{spacing}" style="font-variation-settings: 'wght' {weight}, 'wdth' {stretch}; font-variant-numeric: tabular-nums lining-nums" fill="{fill}"{}>{}</text>"#,
                cy + size * 0.343,
                element.font,
                outline_of(element),
                escape(&fill_text(&element.text, scene)),
            )?;
        }
        ElementKind::Heart if element.url.is_empty() => {
            draw_shape(out, element, &shape_path(Shape::Heart, w, h, 0.0), fill, fraction, scene)?;
        }
        ElementKind::Box => {
            draw_shape(out, element, &shape_path(element.shape, w, h, radius), fill, fraction, scene)?;
        }
        // The server sends uploads along. Linked pictures would mean downloading things for a key.
        ElementKind::Image | ElementKind::Heart if element.url.starts_with("data:image/") => {
            let url = escape(&element.url);
            let id = if element.kind == ElementKind::Heart && element.filling {
                write!(out, r#"<image width="{w}" height="{h}" opacity="{track}" href="{url}"/>"#)?;
                level(out, element, fraction, scene)?
            } else {
                let id = format!("clip{}", out.len());
                write!(out, r#"<clipPath id="{id}"><rect width="{w}" height="{h}" rx="{radius}"/></clipPath>"#)?;
                id
            };
            write!(out, r##"<image width="{w}" height="{h}" clip-path="url(#{id})" href="{url}"/>"##)?;
        }
        ElementKind::Image | ElementKind::Heart => {}
        ElementKind::Ring => {
            let cap = if element.sweep == 360 { "butt" } else { "round" };
            arc(out, element, (0.0, 1.0), fill, cap, track)?;
            if fraction > 0.0 {
                arc(out, element, (0.0, fraction), fill, "round", 1.0)?;
            }
        }
        ElementKind::Speedo => draw_speedo(out, element, scene, fill, fraction)?,
        ElementKind::Bar if element.segments > 0 => {
            let count = f32::from(element.segments);
            let upright = h > w;
            let long = if upright { h } else { w };
            let gap = (long / (count * 4.0)).min(6.0);
            let length = (long - gap * (count - 1.0)) / count;
            let lit = (fraction * count).ceil();
            for index in 0..element.segments {
                let index = f32::from(index);
                let at = index * (length + gap);
                let (left, top, lw, lh) =
                    if upright { (0.0, h - at - length, w, length) } else { (at, 0.0, length, h) };
                // Every lamp has the color of the zone it stands for, like the meter on a mixing desk.
                let value = min + (max - min) * (index + 0.5) / count;
                let by_zone = element.zone_color && is_heart_rate(element.metric);
                let fill = if by_zone { scene.zones.color(scene.zones.zone(value as u16)) } else { fill };
                write!(
                    out,
                    r#"<rect x="{left}" y="{top}" width="{lw}" height="{lh}" rx="{}" fill="{fill}" opacity="{}"/>"#,
                    element.radius.min(lw / 2.0).min(lh / 2.0),
                    if index < lit { 1.0 } else { track },
                )?;
            }
        }
        ElementKind::Bar => {
            write!(out, r#"<rect width="{w}" height="{h}" rx="{radius}" fill="{fill}" opacity="{track}"/>"#)?;
            let (top, fill_w, fill_h) =
                if h > w { (h * (1.0 - fraction), w, h * fraction) } else { (0.0, w * fraction, h) };
            if fraction > 0.0 {
                write!(out, r#"<rect y="{top}" width="{fill_w}" height="{fill_h}" rx="{radius}" fill="{fill}"/>"#)?;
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
        ElementKind::Trace => draw_trace(out, element, scene, fill)?,
        ElementKind::Ripple if scene.reading.is_some() => {
            let most = ((w.min(h) - stroke) / 2.0).max(1.0);
            let beat = beats(scene).fract() as f32;
            for index in 0..element.count {
                let age = (beat + f32::from(index)) / f32::from(element.count);
                write!(
                    out,
                    r#"<circle cx="{cx}" cy="{cy}" r="{:.1}" fill="none" stroke="{fill}" stroke-width="{:.1}" opacity="{:.2}"/>"#,
                    most * (0.3 + 0.7 * age),
                    stroke * (1.0 - age * 0.7),
                    1.0 - age,
                )?;
            }
        }
        ElementKind::Particles if scene.reading.is_some() => draw_particles(out, element, scene, fill)?,
        ElementKind::Ripple | ElementKind::Particles => {}
    }
    out.push_str(&"</g>".repeat(element.animations.len() + 1));
    Ok(())
}

/// Blur and color shifts of an animation, only where there are any.
fn pose_filter(out: &mut String, pose: &motion::Pose) -> Result<String, std::fmt::Error> {
    let (blurred, shifted) = (pose.blur > 0.05, pose.hue.rem_euclid(360.0) > 0.5);
    let lit = (pose.brightness - 1.0).abs() > 0.01;
    if !blurred && !shifted && !lit {
        return Ok(String::new());
    }
    let id = format!("mood{}", out.len());
    write!(
        out,
        r#"<filter id="{id}" x="-30%" y="-30%" width="160%" height="160%" color-interpolation-filters="sRGB">"#
    )?;
    if blurred {
        write!(out, r#"<feGaussianBlur stdDeviation="{:.1}"/>"#, pose.blur)?;
    }
    if shifted {
        write!(out, r#"<feColorMatrix type="hueRotate" values="{:.0}"/>"#, pose.hue)?;
    }
    if lit {
        let slope = format!(r#"type="linear" slope="{:.2}""#, pose.brightness);
        write!(
            out,
            "<feComponentTransfer><feFuncR {slope}/><feFuncG {slope}/><feFuncB {slope}/></feComponentTransfer>"
        )?;
    }
    out.push_str("</filter>");
    Ok(format!(r#" filter="url(#{id})""#))
}

fn outline_of(element: &Element) -> String {
    if element.outline <= 0.0 {
        return String::new();
    }
    // Half of it hides behind the letters.
    let width = element.outline * 2.0;
    let color = &element.outline_color;
    format!(r#" stroke="{color}" stroke-width="{width}" stroke-linejoin="round" paint-order="stroke""#)
}

fn draw_shape(
    out: &mut String,
    element: &Element,
    path: &str,
    fill: &str,
    fraction: f32,
    scene: &Scene,
) -> std::fmt::Result {
    let outline = outline_of(element);
    if !element.filling {
        return write!(out, r#"<path d="{path}" fill="{fill}"{outline}/>"#);
    }
    let track = f32::from(element.track) / 100.0;
    write!(out, r#"<path d="{path}" fill="{fill}" opacity="{track}"/>"#)?;
    let id = level(out, element, fraction, scene)?;
    write!(out, r##"<path d="{path}" fill="{fill}" clip-path="url(#{id})"/>"##)?;
    if !outline.is_empty() {
        write!(out, r#"<path d="{path}" fill="none"{outline}/>"#)?;
    }
    Ok(())
}

/// Clip away what is above a level with a surface that sloshes a little. Returns the name of the clip.
fn level(out: &mut String, element: &Element, fraction: f32, scene: &Scene) -> Result<String, std::fmt::Error> {
    let Element { w, h, .. } = *element;
    let id = format!("level{}", out.len());
    let still = !scene.clock.running || fraction <= 0.0 || fraction >= 1.0;
    let swing = if still { 0.0 } else { h * 0.025 };
    write!(out, r#"<clipPath id="{id}"><path d="M0 {h}"#)?;
    for index in 0..=16u8 {
        let part = f32::from(index) / 16.0;
        let wave = (part * TAU * 1.4 + (seconds(scene) * 2.0) % TAU).sin();
        write!(out, "L{:.1} {:.1}", part * w, h * (1.0 - fraction) + wave * swing)?;
    }
    write!(out, r#"L{w} {h}Z"/></clipPath>"#)?;
    Ok(id)
}

/// Where the arc of a gauge begins, in degrees clockwise from the right. Its gap is at the bottom.
fn arc_start(element: &Element) -> f32 {
    90.0 + (360.0 - f32::from(element.sweep)) / 2.0
}

fn arc_radius(element: &Element) -> f32 {
    ((element.w.min(element.h) - element.stroke) / 2.0).max(1.0)
}

/// Part of a gauge, from one share of its length to another.
fn arc(
    out: &mut String,
    element: &Element,
    (from, to): (f32, f32),
    color: &str,
    cap: &str,
    opacity: f32,
) -> std::fmt::Result {
    let (cx, cy, sweep) = (element.w / 2.0, element.h / 2.0, f32::from(element.sweep));
    let r = arc_radius(element);
    let round = TAU * r;
    write!(
        out,
        r#"<circle cx="{cx}" cy="{cy}" r="{r}" fill="none" stroke="{color}" stroke-width="{}" stroke-linecap="{cap}" stroke-dasharray="{} {round}" transform="rotate({} {cx} {cy})" opacity="{opacity}"/>"#,
        element.stroke,
        round * (to - from) * sweep / 360.0,
        arc_start(element) + from * sweep,
    )
}

fn draw_speedo(out: &mut String, element: &Element, scene: &Scene, fill: &str, fraction: f32) -> std::fmt::Result {
    let Element { w, h, stroke, size, .. } = *element;
    let (min, max) = (f32::from(element.min), end_of(element, scene.zones));
    let (start, sweep, r) = (arc_start(element), f32::from(element.sweep), arc_radius(element));
    let place = |part: f32, distance: f32| {
        let angle = (start + part * sweep).to_radians();
        (w / 2.0 + angle.cos() * distance, h / 2.0 + angle.sin() * distance)
    };
    if element.zone_color && is_heart_rate(element.metric) {
        let part_of = |limit: u8| {
            let value = f32::from(limit) / 100.0 * f32::from(scene.zones.max_hr);
            ((value - min) / (max - min).max(1.0)).clamp(0.0, 1.0)
        };
        let limits = scene.zones.limits.map(part_of);
        let edges = [0.0, limits[0], limits[1], limits[2], limits[3], 1.0];
        for (index, color) in scene.zones.colors.iter().enumerate() {
            let lit = scene.reading.is_some_and(|reading| usize::from(reading.zone) == index + 1);
            arc(out, element, (edges[index], edges[index + 1]), color, "butt", if lit { 1.0 } else { 0.4 })?;
        }
    } else {
        arc(out, element, (0.0, 1.0), fill, "round", f32::from(element.track) / 100.0)?;
        if fraction > 0.0 {
            arc(out, element, (0.0, fraction), fill, "round", 1.0)?;
        }
    }

    let plain = &element.color;
    write!(out, r#"<path fill="none" stroke="{plain}" stroke-width="{}" opacity="0.7" d=""#, (stroke / 8.0).max(1.0))?;
    for index in 0..=20u8 {
        let near = r - stroke * 0.75;
        let long = if index.is_multiple_of(4) { 0.55 } else { 0.25 };
        let part = f32::from(index) / 20.0;
        let (from, to) = (place(part, near), place(part, near - stroke * long));
        write!(out, "M{:.1} {:.1}L{:.1} {:.1}", from.0, from.1, to.0, to.1)?;
    }
    out.push_str(r#""/>"#);
    if element.labels {
        for index in 0..=5u8 {
            let part = f32::from(index) / 5.0;
            let (x, y) = place(part, r - stroke * 1.45 - size * 0.8);
            write!(
                out,
                r#"<text x="{x:.1}" y="{:.1}" text-anchor="middle" opacity="0.85" font-family="'{}', Archivo, sans-serif" font-size="{size}" font-weight="600" style="font-variation-settings: 'wght' 600" fill="{plain}">{}</text>"#,
                y + size * 0.343,
                element.font,
                (min + (max - min) * part).round(),
            )?;
        }
    }
    let long = r - stroke * 1.1;
    let wide = (stroke * 0.28).max(1.0);
    write!(
        out,
        r#"<g transform="translate({} {}) rotate({:.1})" fill="{plain}"><path d="M{back} -{wide}L{long} 0L{back} {wide}Z"/><circle r="{}"/></g>"#,
        w / 2.0,
        h / 2.0,
        start + fraction * sweep,
        wide * 2.2,
        back = -long * 0.16,
    )
}

fn draw_particles(out: &mut String, element: &Element, scene: &Scene, fill: &str) -> std::fmt::Result {
    let Element { w, h, size, .. } = *element;
    let path = shape_path(element.shape, size, size, element.radius);
    let (dx, dy) = (element.direction.to_radians().sin(), -element.direction.to_radians().cos());
    let along = (w * dx).abs() + (h * dy).abs();
    let across = (w * dy).abs() + (h * dx).abs();
    let life = 600.0 / f64::from(element.speed);
    let beats = beats(scene);
    for index in 0..element.count {
        let index = f64::from(index);
        let time = beats / life + (index + f64::from(chance(index, 1.0))) / f64::from(element.count);
        let seed = index + time.floor() * 61.0;
        let age = time.fract() as f32;
        let (side, large, turn) = (chance(seed, 2.0), chance(seed, 3.0), chance(seed, 4.0));
        let forward = (age - 0.5) * along;
        let aside = (side - 0.5) * across * 0.9 + ((age * 2.0 + turn) * TAU).sin() * across * 0.03;
        write!(
            out,
            r#"<path d="{path}" fill="{fill}" opacity="{:.2}" transform="translate({:.1} {:.1}) rotate({:.1}) scale({:.2}) translate({half} {half})"/>"#,
            (age * 6.0).min((1.0 - age) * 3.0).clamp(0.0, 1.0),
            w / 2.0 + dx * forward - dy * aside,
            h / 2.0 + dy * forward + dx * aside,
            (turn - 0.5) * 50.0,
            0.5 + large * 0.6,
            half = -size / 2.0,
        )?;
    }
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
        .replace("{hrv}", &value(|reading, _| reading.hrv.map_or("--".into(), |hrv| hrv.to_string())))
        .replace("{battery}", &value(|reading, _| reading.battery.map_or("--".into(), |battery| battery.to_string())))
        .replace("{zone_name}", &value(|reading, zones| zones.name(reading.zone).to_owned()))
}

pub fn percent(reading: &Reading, zones: &Zones) -> u32 {
    let max = u32::from(zones.max_hr.max(1));
    (u32::from(reading.bpm) * 100 + max / 2) / max
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, VecDeque};

    use hrm_protocol::{Background, BackgroundKind, Condition, ConditionKind, Preset, PresetStyle};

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
        let clock = Clock::still(now, &events);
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
        let all =
            [Pulse, Minimal, Trace, Ring, Zones, Stats, Speedo, Filling, Counter, Monitor, Ripple, Lamps, Hearts, Card];
        for style in all {
            let layout = Preset { style, ..Default::default() }.layout();
            assert!(ink(&layout, Some(&reading())) > 500, "{style:?} is blank");
            assert!(ink(&layout, None) > 10, "{style:?} is blank when offline");
        }
    }

    #[test]
    fn every_background_covers_the_key() {
        use BackgroundKind::{Conic, Linear, Radial, Solid};
        for kind in [Solid, Linear, Radial, Conic] {
            let background = Background {
                kind,
                colors: vec!["#ff0000".into(), "#00ff00".into(), "#0000ff".into()],
                radius: 0.0,
                ..Default::default()
            };
            let layout = Layout { width: 144, height: 144, background, elements: Vec::new() };
            assert_eq!(ink(&layout, None), 144 * 144, "{kind:?}");
        }
        let framed = Background { border: 10.0, ..Default::default() };
        let layout = Layout { width: 144, height: 144, background: framed, elements: Vec::new() };
        assert!((4000..6000).contains(&ink(&layout, None)));
    }

    #[test]
    fn elements_come_and_go_with_their_condition() {
        let element = Element {
            kind: ElementKind::Box,
            condition: Condition { kind: ConditionKind::Zone, from: 4, to: 5, invert: false },
            ..Default::default()
        };
        let layout = Layout { elements: vec![element], ..Default::default() };
        assert_eq!(ink(&layout, Some(&reading())), 0);
        assert!(ink(&layout, Some(&Reading { zone: 4, ..reading() })) > 0);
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
            let layout = |element: &Element| Layout {
                width: 144,
                height: 144,
                elements: vec![element.clone()],
                ..Default::default()
            };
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
            ..Default::default()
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
        let clock = Clock::still(now, &events);
        let scene = Scene { zones: &Zones::default(), reading: None, points: &[], now, clock: &clock };
        let svg = svg(&Picture { background: "#000000", layout: &layout, cover: false, zoom: 1.0 }, &scene);
        assert_eq!(svg.matches("<rect").count(), 1);
        assert!(png_url(&svg).unwrap().starts_with("data:image/png;base64,"));
    }
}
