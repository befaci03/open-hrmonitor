use std::collections::hash_map::RandomState;
use std::fmt;
use std::hash::{BuildHasher, Hasher};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep, timeout, timeout_at};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as Packet;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use crate::{BadName, Decoder, Message, PING, encode_signal, from_base91, to_base91};

const PING_EVERY: Duration = Duration::from_secs(15);
const DEAD_AFTER: Duration = Duration::from_secs(40);
const PATIENCE: Duration = Duration::from_secs(10);
const FIRST_PAUSE: Duration = Duration::from_millis(500);
const LONGEST_PAUSE: Duration = Duration::from_secs(30);

/// How to connect.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Send text instead of binary, for proxies and the like that only let text through.
    pub text: bool,
}

/// The link does not belong to an integration with the SDK protocol for WebSockets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadLink;

impl fmt::Display for BadLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("use the link of an integration with the SDK protocol for WebSockets")
    }
}

impl std::error::Error for BadLink {}

/// Why a signal was not sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalError {
    /// It cannot be called that.
    BadName,
    /// There is no connection right now, or too much is waiting to be sent.
    NotConnected,
}

impl fmt::Display for SignalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadName => BadName.fmt(f),
            Self::NotConnected => f.write_str("not connected"),
        }
    }
}

impl std::error::Error for SignalError {}

/// Follows a heart rate, and connects again whenever the line breaks. Drop it to leave.
pub struct HeartRate {
    messages: mpsc::Receiver<Message>,
    signals: Signals,
}

/// Sends signals from anywhere, also while something else waits for messages.
#[derive(Clone)]
pub struct Signals {
    frames: mpsc::Sender<Vec<u8>>,
    connected: watch::Receiver<bool>,
}

impl HeartRate {
    /// Start to follow a heart rate, in a task of its own. `link` is what the dashboard shows for the
    /// integration. Call it from within a Tokio runtime.
    pub fn connect(link: &str) -> Result<Self, BadLink> {
        Self::connect_with(link, Options::default())
    }

    /// Like [`HeartRate::connect`], with options.
    pub fn connect_with(link: &str, options: Options) -> Result<Self, BadLink> {
        let is_known = link.starts_with("ws://") || link.starts_with("wss://");
        if !is_known || link.into_client_request().is_err() {
            return Err(BadLink);
        }
        let link = match options.text {
            true => format!("{link}{}text", if link.contains('?') { '&' } else { '?' }),
            false => link.to_owned(),
        };
        let (sender, messages) = mpsc::channel(64);
        let (frames, outgoing) = mpsc::channel(16);
        let (connected, is_connected) = watch::channel(false);
        tokio::spawn(run(link, options, sender, outgoing, connected));
        Ok(Self { messages, signals: Signals { frames, connected: is_connected } })
    }

    /// The next message. Waits through interruptions for as long as it takes.
    pub async fn next(&mut self) -> Option<Message> {
        self.messages.recv().await
    }

    /// Whether there is a connection right now.
    pub fn is_connected(&self) -> bool {
        *self.signals.connected.borrow()
    }

    /// Start the automations that wait for this signal.
    pub fn signal(&self, name: &str) -> Result<(), SignalError> {
        self.signals.send(name)
    }

    /// A handle to send signals with while [`HeartRate::next`] is waiting.
    pub fn signals(&self) -> Signals {
        self.signals.clone()
    }
}

impl Signals {
    /// Start the automations that wait for this signal.
    pub fn send(&self, name: &str) -> Result<(), SignalError> {
        let frame = encode_signal(name).map_err(|_| SignalError::BadName)?;
        if !*self.connected.borrow() {
            return Err(SignalError::NotConnected);
        }
        self.frames.try_send(frame).map_err(|_| SignalError::NotConnected)
    }
}

async fn run(
    link: String,
    options: Options,
    sender: mpsc::Sender<Message>,
    mut outgoing: mpsc::Receiver<Vec<u8>>,
    connected: watch::Sender<bool>,
) {
    let mut pause = FIRST_PAUSE;
    while !sender.is_closed() {
        if follow(&link, options, &sender, &mut outgoing, &connected).await {
            pause = FIRST_PAUSE;
        }
        connected.send_replace(false);
        // Signals are for the moment, so none are kept for later.
        while outgoing.try_recv().is_ok() {}
        tokio::select! {
            () = sleep(pause.mul_f64(spread())) => {}
            () = sender.closed() => return,
        }
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}

/// Between 0.75 and 1.25, so that many apps do not come back in the same moment.
fn spread() -> f64 {
    0.75 + (RandomState::new().build_hasher().finish() % 1000) as f64 / 2000.0
}

/// Keep one connection. Tells whether the server had anything to say.
async fn follow(
    link: &str,
    options: Options,
    sender: &mpsc::Sender<Message>,
    outgoing: &mut mpsc::Receiver<Vec<u8>>,
    connected: &watch::Sender<bool>,
) -> bool {
    let mut heard = false;
    let Ok(Ok((mut socket, _))) = timeout(PATIENCE, connect_async(link)).await else { return heard };
    connected.send_replace(true);
    let pack = |frame: &[u8]| match options.text {
        true => Packet::text(to_base91(frame)),
        false => Packet::binary(frame.to_vec()),
    };
    let mut decoder = Decoder::default();
    let mut ping = tokio::time::interval(PING_EVERY);
    let mut dead_at = Instant::now() + DEAD_AFTER;
    loop {
        let frame = tokio::select! {
            packet = timeout_at(dead_at, socket.next()) => {
                let Ok(Some(Ok(packet))) = packet else { return heard };
                dead_at = Instant::now() + DEAD_AFTER;
                heard = true;
                let message = match packet {
                    Packet::Binary(frame) => decoder.decode(&frame),
                    Packet::Text(text) => from_base91(&text).and_then(|frame| decoder.decode(&frame)),
                    Packet::Close(_) => return heard,
                    _ => None,
                };
                match message {
                    None | Some(Message::Pong) => {}
                    Some(message) => if sender.send(message).await.is_err() { return heard },
                }
                continue;
            }
            frame = outgoing.recv() => match frame {
                Some(frame) => pack(&frame),
                None => return heard,
            },
            _ = ping.tick() => pack(&PING),
            () = sender.closed() => {
                let _ = timeout(PATIENCE, socket.close(None)).await;
                return heard;
            }
        };
        if !matches!(timeout(PATIENCE, socket.send(frame)).await, Ok(Ok(()))) {
            return heard;
        }
    }
}
