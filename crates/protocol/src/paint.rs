//! Colors and what they fill.

use serde::{Deserialize, Serialize};

use crate::is_color;

pub const MAX_COLORS: usize = 6;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GradientKind {
    /// Just the plain color.
    #[default]
    None,
    Linear,
    Radial,
}

/// Several colors in place of the single one of an element, evenly spread.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gradient {
    pub kind: GradientKind,
    pub colors: Vec<String>,
    /// Direction of linear ones like in CSS: 0 goes up, 90 to the right.
    pub angle: f32,
}

impl Default for Gradient {
    fn default() -> Self {
        Self { kind: GradientKind::None, colors: vec!["#ff5a6e".into(), "#8a2be2".into()], angle: 90.0 }
    }
}

impl Gradient {
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        check_colors(&self.colors)?;
        check_angle(self.angle)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundKind {
    /// See-through.
    #[default]
    None,
    /// The first color.
    Solid,
    Linear,
    Radial,
    /// Around the center, like a color wheel.
    Conic,
    Picture,
}

/// What lies behind all elements.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Background {
    pub kind: BackgroundKind,
    pub colors: Vec<String>,
    /// Like [`Gradient::angle`]. Color wheels start there.
    pub angle: f32,
    /// Seconds for the gradient to turn once. Zero keeps it still.
    pub turn_s: u16,
    /// Use the color of the current zone in place of the first one.
    pub zone_color: bool,
    /// Percent.
    pub opacity: u8,
    /// Corner radius in percent of the shorter side. 50 makes a pill or a circle.
    pub radius: f32,
    /// Thickness of the frame in pixels.
    pub border: f32,
    pub border_color: String,
    pub url: String,
}

impl Default for Background {
    fn default() -> Self {
        Self {
            kind: BackgroundKind::None,
            colors: vec!["#1d1722".into(), "#5b2140".into()],
            angle: 135.0,
            turn_s: 0,
            zone_color: false,
            opacity: 100,
            radius: 16.0,
            border: 0.0,
            border_color: "#ffffff".into(),
            url: String::new(),
        }
    }
}

impl Background {
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        check_colors(&self.colors)?;
        check_angle(self.angle)?;
        if !is_color(&self.border_color) {
            return Err("Colors must look like #1a2b3c.");
        }
        if self.opacity > 100
            || self.turn_s > 600
            || !(0.0..=50.0).contains(&self.radius)
            || !(0.0..=500.0).contains(&self.border)
        {
            return Err("A setting of the background is out of range.");
        }
        Ok(())
    }
}

fn check_colors(colors: &[String]) -> Result<(), &'static str> {
    if !(1..=MAX_COLORS).contains(&colors.len()) {
        return Err("Choose between 1 and 6 colors.");
    }
    if !colors.iter().all(|color| is_color(color)) {
        return Err("Colors must look like #1a2b3c.");
    }
    Ok(())
}

fn check_angle(angle: f32) -> Result<(), &'static str> {
    if (-360.0..=360.0).contains(&angle) { Ok(()) } else { Err("An angle must be between -360 and 360 degrees.") }
}
