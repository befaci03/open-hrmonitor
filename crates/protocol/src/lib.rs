//! Wire format of the three WebSocket endpoints. See `docs/PROTOCOL.md`.

mod animation;
mod paint;
mod widget;

use serde::{Deserialize, Serialize};

pub use animation::*;
pub use paint::*;
pub use widget::*;

/// Port the server listens on unless told otherwise.
pub const DEFAULT_PORT: u16 = 7373;

/// mDNS service type watches and phones browse for.
pub const MDNS_SERVICE: &str = "_hrmonitor._tcp.local.";

/// Readings outside this range are sensor noise (or a medical emergency we cannot help with).
pub const BPM_RANGE: std::ops::RangeInclusive<u16> = 25..=250;

/// Most samples a single `history` message may carry.
pub const MAX_HISTORY_BATCH: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    WearOs,
    Tizen,
    HealthConnect,
    BleStrap,
    Simulator,
    #[serde(other)]
    Other,
}

impl DeviceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WearOs => "wear_os",
            Self::Tizen => "tizen",
            Self::HealthConnect => "health_connect",
            Self::BleStrap => "ble_strap",
            Self::Simulator => "simulator",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sample {
    /// Unix time in milliseconds at which the reading was taken.
    pub ts: i64,
    pub bpm: u16,
}

/// Sent by a device on `/ws/device`. The first message must be `pair` or `auth`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DeviceMessage {
    /// Trade a pairing code from the dashboard for a permanent token.
    Pair {
        code: String,
        name: String,
        kind: DeviceKind,
        #[serde(default)]
        model: String,
    },
    Auth {
        token: String,
    },
    /// A live reading. The server stamps it on arrival, so watch clock skew is harmless.
    Hr {
        bpm: u16,
        /// Milliseconds between the latest beats, from sensors that know them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rr: Vec<u16>,
    },
    /// How the device itself is doing.
    Status {
        /// Percent.
        battery: u8,
        #[serde(default)]
        charging: bool,
    },
    /// Past readings with their own timestamps. Resending the same ones is safe.
    History {
        samples: Vec<Sample>,
    },
    /// Measuring stopped on purpose, or the watch left the wrist.
    Idle,
}

/// Sent by the server on `/ws/device`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DeviceReply {
    /// Pairing worked. The connection is authenticated from here on.
    Paired {
        device_id: i64,
        token: String,
    },
    /// The token was accepted.
    Ready {
        device_id: i64,
    },
    /// A `history` message was stored.
    Ack {
        accepted: usize,
    },
    /// Sent now and then, for devices that cannot see WebSocket pings. Silence means a dead line.
    Alive,
    Error {
        code: ErrorCode,
        message: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The token is unknown or was revoked. Reconnecting will not help; pair again.
    Unauthorized,
    /// The pairing code is wrong, expired or already used.
    BadCode,
    BadMessage,
    Internal,
}

/// First message a viewer sends on `/ws/widget`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ViewerMessage {
    Auth {
        token: String,
        /// Send uploaded pictures along as small PNGs, for viewers that are not browsers.
        #[serde(default)]
        inline_pictures: bool,
    },
    /// Start the automations that wait for this. Only for links that belong to a Stream Deck.
    Signal { name: String },
}

/// Sent by the server on `/ws/widget` and `/ws/live`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ViewerEvent {
    /// How the widget should look. Sent on connect and after every edit.
    Config {
        widget: Box<ResolvedWidget>,
    },
    /// Readings from the last few minutes, oldest first, so traces do not start out empty.
    Recent {
        points: Vec<RecentPoint>,
    },
    Hr(Reading),
    /// The source said it stopped measuring, or there is no source yet.
    Idle,
    /// Another app triggered the animations that wait for this event.
    Event {
        name: String,
    },
    /// Sent now and then, because browsers cannot see WebSocket pings. Silence means a dead line.
    Alive,
    /// The device list changed. Only sent on `/ws/live`.
    DevicesChanged,
    /// The settings changed. Only sent on `/ws/live`.
    SettingsChanged,
    /// Something an automation wants to be read. Only sent on `/ws/live`.
    Notice {
        text: String,
    },
    /// Integrations were edited, connected or left. Only sent on `/ws/live`.
    IntegrationsChanged,
    OnlineChanged,
    /// Automations were edited, or one of them did something. Only sent on `/ws/live`.
    AutomationsChanged,
    Error {
        code: ErrorCode,
        message: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecentPoint {
    pub age_ms: i64,
    pub bpm: u16,
}

/// A reading that is ready to be displayed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub bpm: u16,
    /// Effort zone, 1 (easiest) to 5 (hardest).
    pub zone: u8,
    pub alert: Option<Alert>,
    /// Age of the reading when this message was sent. Large for sources that sync late.
    pub age_ms: i64,
    pub device_id: i64,
    /// Extremes and average since this device started measuring.
    pub min: u16,
    pub avg: u16,
    pub max: u16,
    /// Heart rate variability (RMSSD) in milliseconds, from sensors that tell the time between beats.
    #[serde(default)]
    pub hrv: Option<u16>,
    /// Charge of the device in percent, if it told us.
    #[serde(default)]
    pub battery: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alert {
    Low,
    High,
}

/// How readings map to effort zones.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Zones {
    pub max_hr: u16,
    /// Percentages of `max_hr` at which zones 2 to 5 begin.
    pub limits: [u8; 4],
    pub colors: [String; 5],
    pub names: [String; 5],
}

impl Default for Zones {
    fn default() -> Self {
        Self {
            max_hr: 190,
            limits: [60, 70, 80, 90],
            colors: ["#5b8def", "#2fae8f", "#e0a526", "#ec7430", "#e0344b"].map(Into::into),
            names: ["Warm-up", "Light", "Moderate", "Hard", "Maximum"].map(Into::into),
        }
    }
}

impl Zones {
    pub fn zone(&self, bpm: u16) -> u8 {
        let percent = u32::from(bpm) * 100 / u32::from(self.max_hr.max(1));
        1 + self.limits.iter().filter(|limit| percent >= u32::from(**limit)).count() as u8
    }

    /// Color of a zone numbered from 1 to 5.
    pub fn color(&self, zone: u8) -> &str {
        &self.colors[usize::from(zone.clamp(1, 5)) - 1]
    }

    pub fn name(&self, zone: u8) -> &str {
        &self.names[usize::from(zone.clamp(1, 5)) - 1]
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if !(100..=240).contains(&self.max_hr) {
            return Err("Maximum heart rate must be between 100 and 240.");
        }
        if !self.limits.is_sorted_by(|a, b| a < b) || self.limits[0] == 0 || self.limits[3] > 100 {
            return Err("Zone limits must go up, from 1 to 100 %.");
        }
        if !self.colors.iter().all(|color| is_color(color)) {
            return Err("Colors must look like #1a2b3c.");
        }
        if self.names.iter().any(|name| name.chars().count() > 24) {
            return Err("Zone names can be at most 24 characters.");
        }
        Ok(())
    }
}

/// Whether this is a plain `#rrggbb` color. Everything else is refused, because colors end up
/// inside generated markup.
pub fn is_color(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_messages_use_the_documented_shape() {
        let hr: DeviceMessage = serde_json::from_str(r#"{"type":"hr","bpm":72}"#).unwrap();
        assert_eq!(hr, DeviceMessage::Hr { bpm: 72, rr: Vec::new() });

        let pair: DeviceMessage =
            serde_json::from_str(r#"{"type":"pair","code":"123456","name":"Watch","kind":"toaster"}"#).unwrap();
        assert!(matches!(pair, DeviceMessage::Pair { kind: DeviceKind::Other, .. }));
    }

    #[test]
    fn zones_split_at_the_configured_percentages() {
        let zones = Zones { max_hr: 200, ..Default::default() };
        let found = [119, 120, 140, 160, 180, 230].map(|bpm| zones.zone(bpm));
        assert_eq!(found, [1, 2, 3, 4, 5, 5]);
        assert_eq!(Zones { max_hr: 0, ..Default::default() }.zone(80), 5, "must not divide by zero");
    }

    #[test]
    fn zone_limits_must_go_up() {
        let zones = |limits| Zones { limits, ..Default::default() };
        assert!(zones([60, 70, 80, 90]).validate().is_ok());
        assert!(zones([60, 60, 80, 90]).validate().is_err());
        assert!(zones([0, 70, 80, 90]).validate().is_err());
    }

    #[test]
    fn colors_cannot_smuggle_markup() {
        assert!(is_color("#1a2B3c"));
        // Seven bytes but not a color; must not panic on the char boundary either.
        for bad in ["red;}*{x", "#ééé", "#12345", "1234567", "#12345\""] {
            assert!(!is_color(bad), "{bad}");
        }
    }
}
