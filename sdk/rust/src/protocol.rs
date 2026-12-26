use std::fmt;
use std::sync::Arc;

/// One of the five effort zones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone {
    /// What the owner calls it.
    pub name: String,
    /// Such as `#2fae8f`.
    pub color: String,
    /// Percent of the maximum heart rate at which it begins.
    pub from: u8,
}

/// Zones and limits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    /// Version of the protocol.
    pub version: u32,
    /// What the owner called this integration.
    pub name: String,
    /// Lower limit in BPM, or 0 when it is off.
    pub alert_low: u16,
    /// Upper limit in BPM, or 0 when it is off.
    pub alert_high: u16,
    /// Maximum heart rate.
    pub max_hr: u16,
    /// The easiest first.
    pub zones: [Zone; 5],
}

/// A limit that a heart rate is beyond.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    /// Below the lower limit.
    Low,
    /// Above the upper limit.
    High,
}

/// A heart rate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    /// Which device measured it.
    pub device_id: u64,
    /// The heart rate.
    pub bpm: u16,
    /// Lowest since the measurement began.
    pub min: u16,
    /// Average since the measurement began.
    pub avg: u16,
    /// Highest since the measurement began.
    pub max: u16,
    /// Percent of the maximum heart rate.
    pub percent: u16,
    /// 1 (easiest) to 5 (hardest).
    pub zone: u8,
    /// Whether it is beyond one of the limits.
    pub alert: Option<Alert>,
    /// How old it was when it was sent, in milliseconds.
    pub age_ms: u64,
    /// Heart rate variability in milliseconds, if the sensor can tell.
    pub hrv: Option<u16>,
    /// Charge in percent, if the device can tell.
    pub battery: Option<u8>,
    hello: Arc<Hello>,
}

impl Reading {
    /// Name of the zone.
    pub fn zone_name(&self) -> &str {
        &self.hello.zones[usize::from(self.zone) - 1].name
    }

    /// Color of the zone, such as `#2fae8f`.
    pub fn zone_color(&self) -> &str {
        &self.hello.zones[usize::from(self.zone) - 1].color
    }
}

/// Anything that the server sends.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Message {
    /// Zones and limits. First after connecting, and again when they change.
    Hello(Arc<Hello>),
    /// A new heart rate.
    Reading(Reading),
    /// Nobody is measuring.
    Idle,
    /// Something that an automation sent.
    Event {
        /// Name of the event.
        name: String,
        /// Its text, with all placeholders filled in.
        text: String,
    },
    /// What the server did not like. The connection stays open.
    Problem(String),
    /// Answer to a ping.
    Pong,
}

/// Reads frames. Keep one per connection, because readings refer to the zones that came before them.
#[derive(Clone, Debug, Default)]
pub struct Decoder {
    hello: Option<Arc<Hello>>,
}

impl Decoder {
    /// Returns nothing for frames that are damaged or from the future. Those are fine to skip.
    pub fn decode(&mut self, frame: &[u8]) -> Option<Message> {
        let mut frame = Frame(frame);
        match frame.byte()? {
            0x01 => {
                let (version, name) = (frame.number()?, frame.text()?);
                let (alert_low, alert_high, max_hr) = (frame.number()?, frame.number()?, frame.number()?);
                let mut zones = [0; 5].map(|from| Zone { name: String::new(), color: String::new(), from });
                for zone in &mut zones[1..] {
                    zone.from = frame.number()?;
                }
                for zone in &mut zones {
                    let [red, green, blue] = [frame.byte()?, frame.byte()?, frame.byte()?];
                    zone.color = format!("#{red:02x}{green:02x}{blue:02x}");
                }
                for zone in &mut zones {
                    zone.name = frame.text()?;
                }
                let hello = Arc::new(Hello { version, name, alert_low, alert_high, max_hr, zones });
                self.hello = Some(hello.clone());
                Some(Message::Hello(hello))
            }
            0x02 => {
                let flags = frame.byte()?;
                let zone = flags >> 4;
                let hello = self.hello.clone().filter(|_| (1..=5).contains(&zone))?;
                let (device_id, bpm) = (frame.number()?, frame.number::<u16>()?);
                let (min, avg, max, age_ms) = (frame.number()?, frame.number()?, frame.number()?, frame.number()?);
                let whole = u32::from(hello.max_hr.max(1));
                Some(Message::Reading(Reading {
                    device_id,
                    bpm,
                    min,
                    avg,
                    max,
                    percent: ((u32::from(bpm) * 100 + whole / 2) / whole).try_into().ok()?,
                    zone,
                    alert: [None, Some(Alert::Low), Some(Alert::High), None][usize::from(flags & 3)],
                    age_ms,
                    hrv: if flags & 4 != 0 { Some(frame.number()?) } else { None },
                    battery: if flags & 8 != 0 { Some(frame.number()?) } else { None },
                    hello,
                }))
            }
            0x03 => Some(Message::Idle),
            0x04 => Some(Message::Event { name: frame.text()?, text: frame.text()? }),
            0x05 => Some(Message::Problem(frame.text()?)),
            0x06 => Some(Message::Pong),
            _ => None,
        }
    }
}

struct Frame<'a>(&'a [u8]);

impl Frame<'_> {
    fn byte(&mut self) -> Option<u8> {
        let (byte, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(*byte)
    }

    fn number<T: TryFrom<u64>>(&mut self) -> Option<T> {
        let mut value = 0;
        for shift in (0..63).step_by(7) {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return T::try_from(value).ok();
            }
        }
        None
    }

    fn text(&mut self) -> Option<String> {
        let length = self.number()?;
        let (text, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        String::from_utf8(text.to_vec()).ok()
    }
}

/// The frame that asks for a [`Message::Pong`].
pub const PING: [u8; 1] = [0x12];

/// A signal cannot be called that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadName;

impl fmt::Display for BadName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a signal needs a name of up to 32 lowercase letters, digits, dashes and underscores")
    }
}

impl std::error::Error for BadName {}

/// The frame that starts the automations waiting for this signal.
pub fn encode_signal(name: &str) -> Result<Vec<u8>, BadName> {
    let is_fine = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_';
    if !(1..=32).contains(&name.len()) || !name.bytes().all(is_fine) {
        return Err(BadName);
    }
    Ok([&[0x11, name.len() as u8], name.as_bytes()].concat())
}
