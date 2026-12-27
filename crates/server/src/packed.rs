//! The SDK protocol: every message is a small binary frame, about a dozen bytes for a reading. Compressing
//! frames of that size would only make them larger. docs/SDK.md describes the format, and the libraries in
//! sdk/ speak it. All of them are tested with sdk/vectors.json, which comes from the tests below.

use serde_json::{Value, json};

const HELLO: u8 = 0x01;
const READING: u8 = 0x02;
const IDLE: u8 = 0x03;
const EVENT: u8 = 0x04;
const ERROR: u8 = 0x05;
const PONG: u8 = 0x06;
const SIGNAL: u8 = 0x11;
const PING: u8 = 0x12;

/// Turn a message for an app into a frame. `None` for messages that have no frame.
pub fn pack(message: &Value) -> Option<Vec<u8>> {
    let mut frame = Vec::with_capacity(32);
    let number = |value: &Value| value.as_i64().unwrap_or(0).max(0) as u64;
    match message["type"].as_str()? {
        "hello" => {
            let zones = &message["zones"];
            frame.push(HELLO);
            put_number(&mut frame, number(&message["version"]));
            put_text(&mut frame, message["name"].as_str()?);
            put_number(&mut frame, number(&message["alert_low"]));
            put_number(&mut frame, number(&message["alert_high"]));
            put_number(&mut frame, number(&zones["max_hr"]));
            for limit in zones["limits"].as_array()? {
                put_number(&mut frame, number(limit));
            }
            for color in zones["colors"].as_array()? {
                let color = u32::from_str_radix(color.as_str()?.strip_prefix('#')?, 16).ok()?;
                frame.extend_from_slice(&color.to_be_bytes()[1..]);
            }
            for name in zones["names"].as_array()? {
                put_text(&mut frame, name.as_str()?);
            }
        }
        "reading" => {
            let alert = match message["alert"].as_str() {
                Some("low") => 1,
                Some("high") => 2,
                _ => 0,
            };
            let (hrv, battery) = (message["hrv"].as_u64(), message["battery"].as_u64());
            let zone = message["zone"].as_u64()? as u8;
            frame.push(READING);
            frame.push(alert | u8::from(hrv.is_some()) << 2 | u8::from(battery.is_some()) << 3 | zone << 4);
            for key in ["device_id", "bpm", "min", "avg", "max", "age_ms"] {
                put_number(&mut frame, number(&message[key]));
            }
            for value in [hrv, battery].into_iter().flatten() {
                put_number(&mut frame, value);
            }
        }
        "idle" => frame.push(IDLE),
        "event" => {
            frame.push(EVENT);
            put_text(&mut frame, message["name"].as_str()?);
            put_text(&mut frame, message["text"].as_str()?);
        }
        "error" => {
            frame.push(ERROR);
            put_text(&mut frame, message["message"].as_str()?);
        }
        "pong" => frame.push(PONG),
        _ => return None,
    }
    Some(frame)
}

/// Read a frame from an app.
pub fn unpack(frame: &[u8]) -> Option<Value> {
    let (kind, mut rest) = frame.split_first()?;
    match *kind {
        SIGNAL => Some(json!({ "type": "signal", "name": take_text(&mut rest)? })),
        PING => Some(json!({ "type": "ping" })),
        _ => None,
    }
}

/// Seven bits per byte, the lowest first. The top bit says that more follow.
fn put_number(frame: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        frame.push(value as u8 | 0x80);
        value >>= 7;
    }
    frame.push(value as u8);
}

fn put_text(frame: &mut Vec<u8>, text: &str) {
    put_number(frame, text.len() as u64);
    frame.extend_from_slice(text.as_bytes());
}

fn take_number(rest: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for shift in (0..63).step_by(7) {
        let (byte, after) = rest.split_first()?;
        *rest = after;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn take_text(rest: &mut &[u8]) -> Option<String> {
    let length = usize::try_from(take_number(rest)?).ok()?;
    let (text, after) = rest.split_at_checked(length)?;
    *rest = after;
    String::from_utf8(text.to_vec()).ok()
}

// Base91, for connections that only carry text. About 23 % larger than binary, where Base64 takes 33 %.

const ALPHABET: &[u8; 91] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!#$%&()*+,./:;<=>?@[]^_`{|}~\"";

pub fn to_base91(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 5 / 4 + 2);
    let (mut queue, mut bits) = (0u32, 0);
    let mut put = |value: u32| text.push(ALPHABET[value as usize] as char);
    for byte in bytes {
        queue |= u32::from(*byte) << bits;
        bits += 8;
        if bits > 13 {
            // 13 bits, or 14 if they are small enough to fit.
            let size = if queue & 8191 > 88 { 13 } else { 14 };
            let value = queue & ((1 << size) - 1);
            queue >>= size;
            bits -= size;
            put(value % 91);
            put(value / 91);
        }
    }
    if bits > 0 {
        put(queue % 91);
        if bits > 7 || queue > 90 {
            put(queue / 91);
        }
    }
    text
}

pub fn from_base91(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len());
    let (mut queue, mut bits, mut first) = (0u32, 0, None);
    for char in text.bytes() {
        let digit = ALPHABET.iter().position(|one| *one == char)? as u32;
        let Some(low) = first.take() else {
            first = Some(digit);
            continue;
        };
        let value = low + digit * 91;
        queue |= value << bits;
        bits += if value & 8191 > 88 { 13 } else { 14 };
        while bits > 7 {
            bytes.push(queue as u8);
            queue >>= 8;
            bits -= 8;
        }
    }
    if let Some(low) = first {
        bytes.push((queue | low << bits) as u8);
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use hrm_protocol::Zones;

    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn reading(changes: Value) -> Value {
        let mut message = json!({
            "type": "reading", "device_id": 1, "bpm": 128, "min": 71, "avg": 104, "max": 143, "zone": 2, "alert": null,
            "age_ms": 420, "hrv": 42, "battery": 80, "percent": 67, "zone_name": "Light", "zone_color": "#2fae8f",
        });
        message.as_object_mut().unwrap().extend(changes.as_object().unwrap().clone());
        message
    }

    /// Frames of every kind with their meaning. Readings refer to the zones of the hello message.
    fn vectors() -> Value {
        let hello = json!({
            "type": "hello", "version": 1, "name": "Lämp ♥", "alert_low": 0, "alert_high": 170, "zones": Zones::default(),
        });
        let to_app = [
            hello,
            reading(json!({})),
            reading(json!({
                "device_id": 300, "bpm": 180, "max": 180, "zone": 5, "alert": "high", "age_ms": 90_000_000, "hrv": null,
                "battery": null, "percent": 95, "zone_name": "Maximum", "zone_color": "#e0344b",
            })),
            reading(json!({
                "bpm": 40, "min": 40, "zone": 1, "alert": "low", "hrv": 0, "battery": null, "percent": 21,
                "zone_name": "Warm-up", "zone_color": "#5b8def",
            })),
            json!({ "type": "idle" }),
            json!({ "type": "event", "name": "done", "text": "at 120 ♥" }),
            json!({ "type": "event", "name": "long", "text": "x".repeat(200) }),
            json!({ "type": "error", "message": "Slow down." }),
            json!({ "type": "pong" }),
        ];
        let from_app = [json!({ "type": "signal", "name": "boo" }), json!({ "type": "ping" })];
        let frame = |bytes: Vec<u8>, message: &Value| json!({ "hex": hex(&bytes), "base91": to_base91(&bytes), "message": message });
        let mut boo = vec![SIGNAL];
        put_text(&mut boo, "boo");
        json!({
            "to_app": to_app.iter().map(|message| frame(pack(message).unwrap(), message)).collect::<Vec<_>>(),
            "from_app": [frame(boo, &from_app[0]), frame(vec![PING], &from_app[1])],
            // To be skipped: an unknown type, and frames that end too soon.
            "nonsense": ["", "7f01", "02", "0220018001", "0405646f", "05ffffffffffffffffffff01"],
        })
    }

    #[test]
    fn the_libraries_are_tested_with_the_latest_format() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../sdk/vectors.json");
        let wanted = format!("{:#}\n", vectors());
        if std::env::var_os("HRM_UPDATE_VECTORS").is_some() {
            std::fs::write(path, &wanted).unwrap();
        }
        let hint = "run the test with HRM_UPDATE_VECTORS=1, and change PROTOCOL_VERSION if old apps would break";
        assert!(std::fs::read_to_string(path).unwrap_or_default() == wanted, "{hint}");
    }

    #[test]
    fn a_reading_is_tiny() {
        let message = reading(json!({}));
        assert_eq!(pack(&message).unwrap().len(), 13);
        assert!(message.to_string().len() > 180);
    }

    #[test]
    fn frames_from_apps_are_read_with_care() {
        assert_eq!(unpack(b"\x11\x03boo"), Some(json!({ "type": "signal", "name": "boo" })));
        assert_eq!(unpack(&[PING]), Some(json!({ "type": "ping" })));
        let endless = [&[SIGNAL][..], &[0xff; 20]].concat();
        for bad in [&b""[..], b"\x11", b"\x11\x04boo", b"\x11\x01\xff", b"\x02\x00", &endless] {
            assert_eq!(unpack(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn base91_gives_back_what_it_got() {
        assert_eq!(to_base91(b"test"), "fPNKd", "the same as everybody else's");
        let mut bytes = Vec::new();
        for step in 0..600u32 {
            assert_eq!(from_base91(&to_base91(&bytes)).as_ref(), Some(&bytes));
            bytes.push(((step * 157) >> 3) as u8);
        }
        assert_eq!(from_base91("not base91 '"), None);
    }
}
