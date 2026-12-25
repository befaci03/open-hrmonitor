//! Shapes, colors and gradients. Rust twin of web/assets/paint.js.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::fmt::Write;
use std::sync::LazyLock;

use hrm_protocol::{Background, BackgroundKind, Element, GradientKind, Layout, Shape};

/// Outlines in a box of 100 by 100, as pairs of absolute coordinates.
static SHAPES: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../web/assets/shapes.json")).expect("shapes.json is checked by a test")
});
const WEDGES: usize = 180;

/// Outline of a shape, stretched to a size.
pub fn shape_path(shape: Shape, w: f32, h: f32, radius: f32) -> String {
    let name = match shape {
        Shape::Rectangle => {
            let r = radius.min(w / 2.0).min(h / 2.0);
            return format!(
                "M{r} 0H{}A{r} {r} 0 0 1 {w} {r}V{}A{r} {r} 0 0 1 {} {h}H{r}A{r} {r} 0 0 1 0 {}V{r}A{r} {r} 0 0 1 {r} 0Z",
                w - r,
                h - r,
                w - r,
                h - r,
            );
        }
        Shape::Ellipse => "ellipse",
        Shape::Triangle => "triangle",
        Shape::Diamond => "diamond",
        Shape::Hexagon => "hexagon",
        Shape::Star => "star",
        Shape::Heart => "heart",
        Shape::Drop => "drop",
        Shape::Bolt => "bolt",
    };
    let mut out = String::new();
    let mut number = String::new();
    let mut across = true;
    // The extra character flushes a number at the very end.
    for char in SHAPES.get(name).map_or("", String::as_str).chars().chain([' ']) {
        if char.is_ascii_digit() || char == '.' {
            number.push(char);
            continue;
        }
        if let Ok(value) = number.parse::<f32>() {
            let _ = write!(out, "{:.2}", value * if across { w } else { h } / 100.0);
            across = !across;
            number.clear();
        }
        out.push(char);
    }
    out
}

/// Write a gradient definition and return its name.
fn gradient(out: &mut String, radial: bool, colors: &[&str], angle: f32, w: f32, h: f32) -> String {
    let id = format!("paint{}", out.len());
    let (cx, cy) = (w / 2.0, h / 2.0);
    let tag = if radial { "radialGradient" } else { "linearGradient" };
    let _ = write!(out, r#"<{tag} id="{id}" gradientUnits="userSpaceOnUse" "#);
    if radial {
        let _ = write!(out, r#"cx="{cx}" cy="{cy}" r="{}">"#, w.hypot(h) / 2.0);
    } else {
        let (dx, dy) = (angle.to_radians().sin(), -angle.to_radians().cos());
        let half = ((w * dx).abs() + (h * dy).abs()) / 2.0;
        let _ = write!(
            out,
            r#"x1="{}" y1="{}" x2="{}" y2="{}">"#,
            cx - dx * half,
            cy - dy * half,
            cx + dx * half,
            cy + dy * half
        );
    }
    for (index, color) in colors.iter().enumerate() {
        let offset = index as f32 / colors.len().saturating_sub(1).max(1) as f32;
        let _ = write!(out, r#"<stop offset="{offset}" stop-color="{color}"/>"#);
    }
    let _ = write!(out, "</{tag}>");
    format!("url(#{id})")
}

/// The first color gives way to the one of the zone.
fn with_zone<'a>(colors: &'a [String], zone: Option<&'a str>) -> Vec<&'a str> {
    let own = colors.iter().map(String::as_str);
    zone.into_iter().chain(own.skip(usize::from(zone.is_some()))).collect()
}

/// What goes into the `fill` of an element.
pub fn element_paint(out: &mut String, element: &Element, zone: Option<&str>) -> String {
    let radial = match element.gradient.kind {
        GradientKind::None => return zone.unwrap_or(&element.color).to_owned(),
        GradientKind::Linear => false,
        GradientKind::Radial => true,
    };
    let colors = with_zone(&element.gradient.colors, zone);
    gradient(out, radial, &colors, element.gradient.angle, element.w, element.h)
}

/// Draw what lies behind all elements. `seconds` moves gradients that turn.
pub fn background(out: &mut String, layout: &Layout, zone: Option<&str>, seconds: f32) {
    let Background { kind, border, opacity, angle, turn_s, .. } = layout.background;
    let background = &layout.background;
    if kind == BackgroundKind::None && border <= 0.0 {
        return;
    }
    let (w, h) = (f32::from(layout.width), f32::from(layout.height));
    let radius = w.min(h) * background.radius / 100.0;
    let outline = shape_path(Shape::Rectangle, w, h, radius);
    let colors = with_zone(&background.colors, zone.filter(|_| background.zone_color));
    let angle = if turn_s > 0 { angle + seconds / f32::from(turn_s) * 360.0 } else { angle };
    let _ = write!(out, r#"<g opacity="{}">"#, f32::from(opacity) / 100.0);
    match kind {
        BackgroundKind::None => {}
        BackgroundKind::Solid => {
            let _ = write!(out, r#"<path d="{outline}" fill="{}"/>"#, colors[0]);
        }
        BackgroundKind::Linear | BackgroundKind::Radial => {
            let fill = gradient(out, kind == BackgroundKind::Radial, &colors, angle, w, h);
            let _ = write!(out, r#"<path d="{outline}" fill="{fill}"/>"#);
        }
        BackgroundKind::Conic | BackgroundKind::Picture => {
            let id = format!("clip{}", out.len());
            let _ = write!(out, r##"<clipPath id="{id}"><path d="{outline}"/></clipPath><g clip-path="url(#{id})">"##);
            if kind == BackgroundKind::Conic {
                let _ = write!(out, r#"<g transform="translate({} {}) rotate({angle})">"#, w / 2.0, h / 2.0);
                wedges(out, &colors, w.hypot(h) / 2.0);
                out.push_str("</g>");
            } else if background.url.starts_with("data:image/") {
                let _ = write!(
                    out,
                    r#"<image width="{w}" height="{h}" preserveAspectRatio="xMidYMid slice" href="{}"/>"#,
                    crate::render::escape(&background.url)
                );
            }
            out.push_str("</g>");
        }
    }
    if border > 0.0 {
        let half = border / 2.0;
        let inner =
            shape_path(Shape::Rectangle, (w - border).max(1.0), (h - border).max(1.0), (radius - half).max(0.0));
        let _ = write!(
            out,
            r#"<path d="{inner}" transform="translate({half} {half})" fill="none" stroke="{}" stroke-width="{border}"/>"#,
            background.border_color
        );
    }
    out.push_str("</g>");
}

/// SVG knows no color wheels, so build one from slices. They overlap a little to hide the seams.
fn wedges(out: &mut String, colors: &[&str], r: f32) {
    for index in 0..WEDGES {
        let at = index as f32 / WEDGES as f32 * colors.len() as f32;
        let step = (at as usize).min(colors.len() - 1);
        let next = colors[(step + 1) % colors.len()];
        let point = |part: f32| {
            let angle = part / WEDGES as f32 * TAU;
            (angle.sin() * r, -angle.cos() * r)
        };
        let (from, to) = (point(index as f32), point(index as f32 + 1.6));
        let _ = write!(
            out,
            r#"<path d="M0 0L{:.1} {:.1}L{:.1} {:.1}Z" fill="{}"/>"#,
            from.0,
            from.1,
            to.0,
            to.1,
            mix(colors[step], next, at - step as f32)
        );
    }
}

fn mix(from: &str, to: &str, t: f32) -> String {
    let channel = |color: &str, at: usize| {
        color.get(at..at + 2).and_then(|part| u8::from_str_radix(part, 16).ok()).map_or(0.0, f32::from)
    };
    let blend = |at| (channel(from, at) + (channel(to, at) - channel(from, at)) * t).round() as u8;
    format!("#{:02x}{:02x}{:02x}", blend(1), blend(3), blend(5))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_has_an_outline_that_fits_its_box() {
        use Shape::*;
        assert_eq!(SHAPES.len(), 8);
        for shape in [Rectangle, Ellipse, Triangle, Diamond, Hexagon, Star, Heart, Drop, Bolt] {
            let path = shape_path(shape, 50.0, 200.0, 5.0);
            assert!(path.starts_with('M') && path.trim_end().ends_with('Z'), "{shape:?}: {path}");
        }
        assert_eq!(
            shape_path(Diamond, 50.0, 200.0, 0.0).trim_end(),
            "M25.00 0.00L50.00 100.00L25.00 200.00L0.00 100.00Z"
        );
    }

    #[test]
    fn colors_blend() {
        assert_eq!(mix("#000000", "#ff8000", 0.5), "#804000");
    }
}
