//! What can be configured in the property inspectors. Field names match the form controls there.

use hrm_protocol::is_color;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use tokio::sync::watch;

use crate::link::Link;

/// The link used by every key that does not have its own.
static SHARED_LINK: std::sync::LazyLock<watch::Sender<String>> =
    std::sync::LazyLock::new(|| watch::Sender::new(String::new()));

pub fn set_shared_link(link: &str) {
    SHARED_LINK.send_if_modified(|current| {
        let changed = current != link;
        link.clone_into(current);
        changed
    });
}

pub fn shared_link() -> watch::Receiver<String> {
    SHARED_LINK.subscribe()
}

/// Turn whatever the inspector stored into a value, falling back to the default instead of
/// refusing the whole key over one odd field.
fn lenient<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned + Default>(
    deserializer: D,
) -> Result<T, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(deserializer)?).unwrap_or_default())
}

macro_rules! choices {
    ($(#[$meta:meta])* $name:ident { $first:ident $(, $rest:ident)* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { #[default] $first $(, $rest)* }
    };
}

choices!(Face { Heart, Number, Ring, Trace, Bar, Zones });
choices!(Shown { Bpm, Min, Avg, Max, Percent, Zone });
choices!(Offline { Dashes, LastReading, Blank, Text });
choices!(Press { Nothing, NextValue, OpenDashboard, OpenWidget, OpenLink, Signal });
choices!(Fit { Contain, Cover });

impl Shown {
    pub const ALL: [Self; 6] = [Self::Bpm, Self::Min, Self::Avg, Self::Max, Self::Percent, Self::Zone];

    /// The value `steps` further along, wrapping around at both ends.
    pub fn step(self, steps: i64) -> Self {
        let position = Self::ALL.iter().position(|shown| *shown == self).unwrap_or(0) as i64;
        Self::ALL[(position + steps).rem_euclid(Self::ALL.len() as i64) as usize]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HeartRateSettings {
    #[serde(deserialize_with = "lenient")]
    pub link: String,
    #[serde(deserialize_with = "lenient")]
    pub face: Face,
    #[serde(deserialize_with = "lenient")]
    pub shown: Shown,
    /// Empty names the shown value automatically.
    #[serde(deserialize_with = "lenient")]
    pub label: String,
    pub show_label: bool,

    pub background_color: String,
    pub text_color: String,
    pub accent_color: String,
    pub zone_accent: bool,
    pub zone_background: bool,

    /// Percent of the normal size.
    pub number_size: f32,
    pub label_size: f32,
    pub weight: u16,
    pub stretch: u8,
    pub thickness: f32,

    pub trace_seconds: u16,
    pub gauge_min: u16,
    /// Zero stands for the owner's maximum heart rate.
    pub gauge_max: u16,

    pub animate: bool,
    pub flash_alerts: bool,
    /// Limits for this key only. Zero leaves it to the dashboard.
    pub alert_low: u16,
    pub alert_high: u16,

    #[serde(deserialize_with = "lenient")]
    pub offline: Offline,
    #[serde(deserialize_with = "lenient")]
    pub offline_text: String,
    /// Zero uses the delay configured for the widget.
    pub stale_after_s: u32,

    #[serde(deserialize_with = "lenient")]
    pub press: Press,
    #[serde(deserialize_with = "lenient")]
    pub press_link: String,
    /// Starts the automations that wait for this signal.
    pub press_signal: String,
}

impl Default for HeartRateSettings {
    fn default() -> Self {
        Self {
            link: String::new(),
            face: Face::default(),
            shown: Shown::default(),
            label: String::new(),
            show_label: true,
            background_color: "#1d1722".into(),
            text_color: "#ffffff".into(),
            accent_color: "#e8344e".into(),
            zone_accent: true,
            zone_background: false,
            number_size: 100.0,
            label_size: 100.0,
            weight: 800,
            stretch: 75,
            thickness: 100.0,
            trace_seconds: 60,
            gauge_min: 40,
            gauge_max: 0,
            animate: true,
            flash_alerts: true,
            alert_low: 0,
            alert_high: 0,
            offline: Offline::default(),
            offline_text: "Offline".into(),
            stale_after_s: 0,
            press: Press::default(),
            press_link: String::new(),
            press_signal: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebWidgetSettings {
    #[serde(deserialize_with = "lenient")]
    pub link: String,
    #[serde(deserialize_with = "lenient")]
    pub fit: Fit,
    /// Percent.
    pub zoom: f32,
    pub background_color: String,
    pub animate: bool,
    #[serde(deserialize_with = "lenient")]
    pub press: Press,
    #[serde(deserialize_with = "lenient")]
    pub press_link: String,
    /// Starts the automations that wait for this signal.
    pub press_signal: String,
}

impl Default for WebWidgetSettings {
    fn default() -> Self {
        Self {
            link: String::new(),
            fit: Fit::default(),
            zoom: 100.0,
            background_color: "#1d1722".into(),
            animate: true,
            press: Press::default(),
            press_link: String::new(),
            press_signal: String::new(),
        }
    }
}

/// Colors end up inside markup, so anything that is not one is replaced.
pub fn color_or<'a>(color: &'a str, fallback: &'a str) -> &'a str {
    if is_color(color) { color } else { fallback }
}

/// The link a key should use: its own, or the shared one.
pub fn effective_link(own: &str, shared: &str) -> Option<Link> {
    Link::parse(if own.trim().is_empty() { shared } else { own })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_choice_does_not_break_the_key() {
        let settings: HeartRateSettings =
            serde_json::from_str(r#"{ "face": "hologram", "shown": "max", "stretch": 90 }"#).unwrap();
        assert_eq!((settings.face, settings.shown, settings.stretch), (Face::Heart, Shown::Max, 90));
    }

    #[test]
    fn stepping_through_values_wraps_around() {
        assert_eq!(Shown::Bpm.step(-1), Shown::Zone);
        assert_eq!(Shown::Zone.step(1), Shown::Bpm);
        assert_eq!(Shown::Bpm.step(-13), Shown::Zone);
    }
}
