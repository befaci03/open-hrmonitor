//! `cargo run -p open-hrmonitor --example print -- ws://localhost:7373/ws/integration/…`

use open_hrmonitor::{HeartRate, Message};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let link = std::env::args().nth(1).ok_or("Pass the link of your integration.")?;
    let mut heart = HeartRate::connect(&link)?;
    while let Some(message) = heart.next().await {
        match message {
            Message::Reading(reading) => println!("{} BPM, {}", reading.bpm, reading.zone_name()),
            Message::Idle => println!("Nobody is measuring."),
            Message::Event { name, text } => println!("An automation says {name}: {text}"),
            _ => {}
        }
    }
    Ok(())
}
