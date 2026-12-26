use futures_util::{SinkExt, StreamExt};
use open_hrmonitor::{
    Alert, Decoder, HeartRate, Message, PING, Reading, SignalError, encode_signal, from_base91, to_base91,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message as Packet;

fn vectors() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../vectors.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn unhex(text: &Value) -> Vec<u8> {
    let text = text.as_str().unwrap();
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap()).collect()
}

fn describe(message: &Message) -> Value {
    match message {
        Message::Hello(hello) => {
            let zones = &hello.zones;
            json!({
                "type": "hello", "version": hello.version, "name": hello.name, "alert_low": hello.alert_low,
                "alert_high": hello.alert_high, "zones": {
                    "max_hr": hello.max_hr, "limits": zones[1..].iter().map(|zone| zone.from).collect::<Vec<_>>(),
                    "colors": zones.each_ref().map(|zone| &zone.color), "names": zones.each_ref().map(|zone| &zone.name),
                },
            })
        }
        Message::Reading(reading) => {
            let Reading { device_id, bpm, min, avg, max, percent, zone, alert, age_ms, hrv, battery, .. } = reading;
            let alert = alert.map(|alert| if alert == Alert::Low { "low" } else { "high" });
            json!({
                "type": "reading", "device_id": device_id, "bpm": bpm, "min": min, "avg": avg, "max": max, "zone": zone,
                "percent": percent, "alert": alert, "age_ms": age_ms, "hrv": hrv, "battery": battery,
                "zone_name": reading.zone_name(), "zone_color": reading.zone_color(),
            })
        }
        Message::Idle => json!({ "type": "idle" }),
        Message::Event { name, text } => json!({ "type": "event", "name": name, "text": text }),
        Message::Problem(message) => json!({ "type": "error", "message": message }),
        _ => json!({ "type": "pong" }),
    }
}

#[test]
fn frames_mean_what_the_server_says() {
    let vectors = vectors();
    let mut decoder = Decoder::default();
    for one in vectors["to_app"].as_array().unwrap() {
        let frame = unhex(&one["hex"]);
        assert_eq!(describe(&decoder.decode(&frame).unwrap()), one["message"]);
        assert_eq!(to_base91(&frame), one["base91"]);
        assert_eq!(from_base91(one["base91"].as_str().unwrap()).unwrap(), frame);
        // Later versions may add something at the end.
        assert_eq!(describe(&decoder.decode(&[&frame[..], &[0, 0xff]].concat()).unwrap()), one["message"]);
    }
    assert_eq!(encode_signal("boo").unwrap(), unhex(&vectors["from_app"][0]["hex"]));
    assert_eq!(PING.to_vec(), unhex(&vectors["from_app"][1]["hex"]));
}

#[test]
fn nonsense_is_skipped() {
    let vectors = vectors();
    let mut decoder = Decoder::default();
    assert_eq!(decoder.decode(&unhex(&vectors["to_app"][1]["hex"])), None, "a reading needs zones");
    decoder.decode(&unhex(&vectors["to_app"][0]["hex"]));
    for one in vectors["nonsense"].as_array().unwrap() {
        assert_eq!(decoder.decode(&unhex(one)), None, "{one}");
    }
    for name in ["", "No spaces", &"x".repeat(33)] {
        assert!(encode_signal(name).is_err(), "{name}");
    }
    assert_eq!(from_base91("'"), None);
}

#[tokio::test]
async fn a_broken_line_comes_back() {
    let frames: Vec<_> = vectors()["to_app"].as_array().unwrap()[..2].iter().map(|one| unhex(&one["hex"])).collect();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let link = format!("ws://{}/", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let mut heard = Vec::new();
        while heard.len() < 2 {
            let mut socket = accept_async(listener.accept().await.unwrap().0).await.unwrap();
            for frame in &frames {
                socket.send(Packet::binary(frame.clone())).await.unwrap();
            }
            loop {
                match socket.next().await.unwrap().unwrap() {
                    Packet::Binary(frame) if *frame == PING => {}
                    packet => break heard.push(packet.into_data().to_vec()),
                }
            }
        }
        heard
    });

    assert!(HeartRate::connect("https://a.example").is_err());
    let mut heart = HeartRate::connect(&link).unwrap();
    assert_eq!(heart.signal("boo"), Err(SignalError::NotConnected));
    for _ in 0..2 {
        assert!(matches!(heart.next().await, Some(Message::Hello(_))));
        assert!(matches!(heart.next().await, Some(Message::Reading(reading)) if reading.bpm == 128));
        heart.signal("boo").unwrap();
    }
    assert_eq!(server.await.unwrap(), [encode_signal("boo").unwrap(), encode_signal("boo").unwrap()]);
}
