//! Shows the heart rate as a status in Discord. The Discord app takes these from programs on the same
//! computer, so this needs no password and nothing to log in to.

use std::io;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::{Instant, timeout};

use crate::AppState;
use crate::automations::fill_in;
use crate::integrations::{Config, Connected, Integration, now_s, report};

const RETRY_AFTER: Duration = Duration::from_secs(15);
/// Discord ignores changes that come faster than this.
const UPDATE_EVERY: Duration = Duration::from_secs(15);
const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_FRAME: u32 = 64 * 1024;

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

trait Pipe: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Pipe for T {}

#[cfg(unix)]
async fn connect() -> Option<Box<dyn Pipe>> {
    let known = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"];
    let folders = known.iter().filter_map(std::env::var_os).chain(["/tmp".into()]);
    for folder in folders.map(std::path::PathBuf::from) {
        // Flatpak and Snap keep theirs in folders of their own.
        for inside in ["", "app/com.discordapp.Discord", ".flatpak/com.discordapp.Discord/xdg-run", "snap.discord"] {
            for number in 0..10 {
                let path = folder.join(inside).join(format!("discord-ipc-{number}"));
                if let Ok(pipe) = tokio::net::UnixStream::connect(path).await {
                    return Some(Box::new(pipe));
                }
            }
        }
    }
    None
}

#[cfg(windows)]
async fn connect() -> Option<Box<dyn Pipe>> {
    (0..10).find_map(|number| {
        let pipe = tokio::net::windows::named_pipe::ClientOptions::new();
        pipe.open(format!(r"\\.\pipe\discord-ipc-{number}")).ok().map(|pipe| Box::new(pipe) as Box<dyn Pipe>)
    })
}

async fn write(pipe: &mut (impl AsyncWrite + Unpin), op: u32, message: &Value) -> io::Result<()> {
    let text = message.to_string();
    let mut frame = Vec::with_capacity(8 + text.len());
    frame.extend(op.to_le_bytes());
    frame.extend((text.len() as u32).to_le_bytes());
    frame.extend(text.as_bytes());
    timeout(TIMEOUT, pipe.write_all(&frame)).await?
}

async fn read(pipe: &mut (impl AsyncRead + Unpin)) -> io::Result<(u32, Value)> {
    let op = pipe.read_u32_le().await?;
    let length = pipe.read_u32_le().await?;
    if length > MAX_FRAME {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; length as usize];
    pipe.read_exact(&mut bytes).await?;
    Ok((op, serde_json::from_slice(&bytes).unwrap_or_default()))
}

/// Keep the status up to date for as long as this runs.
pub async fn run(state: AppState, integration: Integration) {
    loop {
        let problem = follow(&state, &integration).await;
        report(&state, integration.id, Some(problem));
        tokio::time::sleep(RETRY_AFTER).await;
    }
}

/// Returns why it ended.
async fn follow(state: &AppState, integration: &Integration) -> String {
    const GONE: &str = "Discord closed the connection.";
    let Config::Discord { application_id, .. } = &integration.config else { return String::new() };
    let Some(mut pipe) = connect().await else {
        return "Discord is not running on the computer of the server.".into();
    };
    if write(&mut pipe, HANDSHAKE, &json!({ "v": 1, "client_id": application_id })).await.is_err() {
        return GONE.into();
    }
    match timeout(TIMEOUT, read(&mut pipe)).await {
        Ok(Ok((FRAME, _))) => {}
        Ok(Ok((_, refusal))) => {
            let reason = refusal["message"].as_str().unwrap_or("no reason given");
            return format!("Discord refused: {reason}. Is the application ID right?");
        }
        _ => return "Discord does not answer.".into(),
    }
    let _connected = Connected::new(state, integration.id);

    let (mut reader, mut writer) = tokio::io::split(pipe);
    // Reading in between must not lose half a message, so it gets a task of its own.
    let (sender, mut answers) = tokio::sync::mpsc::channel(8);
    tokio::spawn(async move {
        while let Ok(answer) = read(&mut reader).await {
            if sender.send(answer).await.is_err() {
                return;
            }
        }
    });

    let mut since = None;
    let mut shown = Value::Null;
    let mut last_update: Option<Instant> = None;
    let mut every = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            answer = answers.recv() => match answer {
                Some((PING, message)) => {
                    if write(&mut writer, PONG, &message).await.is_err() {
                        return GONE.into();
                    }
                }
                Some((CLOSE, _)) | None => return GONE.into(),
                Some((_, message)) if message["evt"] == "ERROR" => {
                    let reason = message["data"]["message"].as_str().unwrap_or("no reason given");
                    report(state, integration.id, Some(format!("Discord refused: {reason}")));
                }
                Some(_) => {}
            },
            _ = every.tick() => {
                let activity = activity(state, integration, &mut since);
                if activity == shown || last_update.is_some_and(|at| at.elapsed() < UPDATE_EVERY) {
                    continue;
                }
                let update = json!({
                    "cmd": "SET_ACTIVITY",
                    "nonce": now_s().to_string(),
                    "args": { "pid": std::process::id(), "activity": activity },
                });
                if write(&mut writer, FRAME, &update).await.is_err() {
                    return GONE.into();
                }
                shown = activity;
                last_update = Some(Instant::now());
            }
        }
    }
}

/// What to show right now. Nothing while nobody measures.
fn activity(state: &AppState, integration: &Integration, since: &mut Option<i64>) -> Value {
    let Config::Discord { details, state: second, elapsed, .. } = &integration.config else { return Value::Null };
    let measuring = state.hub.current(integration.device_id).filter(|(id, _)| state.hub.is_measuring(*id));
    let Some((_, current)) = measuring else {
        *since = None;
        return Value::Null;
    };
    let zones = &state.settings().zones;
    let mut activity = json!({});
    for (key, text) in [("details", details), ("state", second)] {
        let text = fill_in(text.trim(), current, zones, str::to_owned);
        // Discord turns down anything shorter or longer.
        if text.chars().count() >= 2 {
            activity[key] = text.chars().take(128).collect::<String>().into();
        }
    }
    let start = *since.get_or_insert_with(now_s);
    if *elapsed {
        activity["timestamps"] = json!({ "start": start });
    }
    activity
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn frames_come_back_as_they_were_sent() {
        let (mut ours, mut theirs) = tokio::io::duplex(1024);
        let message = json!({ "cmd": "SET_ACTIVITY", "args": { "state": "Zone 3 ♥" } });
        write(&mut ours, FRAME, &message).await.unwrap();
        assert_eq!(read(&mut theirs).await.unwrap(), (FRAME, message));
        theirs.write_all(&[1, 0, 0, 0, 255, 255, 255, 255]).await.unwrap();
        assert!(read(&mut ours).await.is_err(), "a frame of 4 GB");
    }
}
