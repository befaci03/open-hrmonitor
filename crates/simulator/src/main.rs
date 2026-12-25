use std::time::Duration;

use anyhow::{Context, bail};
use clap::{ArgGroup, Parser};
use futures_util::{SinkExt, StreamExt};
use hrm_protocol::{DeviceKind, DeviceMessage, DeviceReply};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

/// Pretends to be a watch, for testing overlays without breaking a sweat.
#[derive(Parser)]
#[command(version)]
#[command(group(ArgGroup::new("identity").required(true).args(["code", "token"])))]
struct Cli {
    /// Server address.
    #[arg(long, default_value = "ws://localhost:7373")]
    server: String,

    /// Six-digit pairing code from the dashboard.
    #[arg(long)]
    code: Option<String>,

    /// Token printed by an earlier run.
    #[arg(long, env = "HRM_SIM_TOKEN", hide_env_values = true)]
    token: Option<String>,

    /// Heart rate to hover around.
    #[arg(long, default_value_t = 95, value_parser = clap::value_parser!(u16).range(40..=200))]
    around: u16,

    /// Milliseconds between readings.
    #[arg(long, default_value_t = 1000, value_parser = clap::value_parser!(u64).range(100..))]
    interval_ms: u64,
}

fn encode(message: &DeviceMessage) -> anyhow::Result<Message> {
    Ok(Message::text(serde_json::to_string(message)?))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let url = format!("{}/ws/device", cli.server.trim_end_matches('/'));
    let (mut socket, _) = connect_async(&url).await.with_context(|| format!("cannot reach {url}"))?;

    let hello = match (cli.code, cli.token) {
        (Some(code), _) => {
            DeviceMessage::Pair { code, name: "Simulator".into(), kind: DeviceKind::Simulator, model: String::new() }
        }
        (None, Some(token)) => DeviceMessage::Auth { token },
        (None, None) => bail!("pass --code or --token"),
    };
    socket.send(encode(&hello)?).await?;

    let mut ticks = tokio::time::interval(Duration::from_millis(cli.interval_ms));
    let mut ready = false;
    let mut sent = 0_u64;
    let mut bpm = f64::from(cli.around);
    // Effort drifts slowly; the reading chases it with a little noise, like a real heart would.
    let mut target = bpm;
    loop {
        tokio::select! {
            message = socket.next() => match message.context("the server closed the connection")?? {
                Message::Text(text) => match serde_json::from_str(&text)? {
                    DeviceReply::Alive => {}
                    DeviceReply::Paired { token, .. } => {
                        println!("Paired. Next time run with --token {token}");
                        ready = true;
                    }
                    DeviceReply::Ready { .. } => ready = true,
                    DeviceReply::Ack { .. } => {}
                    DeviceReply::Error { message, .. } => bail!(message),
                },
                Message::Close(_) => bail!("the server closed the connection"),
                _ => {}
            },
            _ = ticks.tick(), if ready => {
                if fastrand::u8(..) < 16 {
                    target = f64::from(cli.around) + (fastrand::f64() - 0.4) * 60.0;
                }
                bpm += (target - bpm) * 0.08 + (fastrand::f64() - 0.5) * 2.5;
                let reading = bpm.round().clamp(40.0, 220.0) as u16;
                let beat = 60_000.0 / bpm;
                let rr = vec![(beat + (fastrand::f64() - 0.5) * 60.0) as u16];
                socket.send(encode(&DeviceMessage::Hr { bpm: reading, rr })?).await?;
                // One percent a minute, which is not that far from the truth.
                if sent.is_multiple_of(60) {
                    let battery = 100 - (sent / 60 % 100) as u8;
                    socket.send(encode(&DeviceMessage::Status { battery, charging: false })?).await?;
                }
                sent += 1;
                println!("{reading} BPM");
            }
        }
    }
}
