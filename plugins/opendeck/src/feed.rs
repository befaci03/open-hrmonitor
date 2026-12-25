//! Live connection to the server. Keys that use the same link share one.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use hrm_protocol::{ErrorCode, Reading, ResolvedWidget, ViewerEvent, ViewerMessage};
use tokio::sync::{mpsc, watch};
use tokio::task::AbortHandle;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

use crate::link::Link;

const KEEP: Duration = Duration::from_secs(300);
/// The server pings every 15 seconds, so silence this long means the connection is dead.
const SILENCE: Duration = Duration::from_secs(40);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Connecting,
    Online,
    Unreachable,
    /// The link was replaced or its widget deleted.
    Refused,
}

/// Everything known about a widget at the moment.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub status: Status,
    pub widget: Option<Arc<ResolvedWidget>>,
    pub reading: Option<TimedReading>,
    /// Readings of the last few minutes, oldest first.
    pub points: VecDeque<Point>,
    /// When other apps last triggered each event.
    pub events: HashMap<String, Instant>,
    /// When readings started, the number changed and the zone changed.
    pub started: Option<Instant>,
    pub changed: Option<Instant>,
    pub moved_on: Option<Instant>,
}

#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub at: Instant,
    pub bpm: u16,
    /// How often the heart has beaten since the first reading.
    pub beats: f64,
}

impl Point {
    pub fn push(points: &mut VecDeque<Self>, at: Instant, bpm: u16) {
        let beats = points.back().map_or(0.0, |last| {
            last.beats + at.saturating_duration_since(last.at).as_secs_f64() * f64::from(last.bpm) / 60.0
        });
        points.push_back(Self { at, bpm, beats });
    }
}

#[derive(Clone, Debug)]
pub struct TimedReading {
    pub taken: Instant,
    pub reading: Reading,
}

pub struct Feed {
    pub state: watch::Receiver<State>,
    signals: mpsc::Sender<String>,
    task: AbortHandle,
}

impl Feed {
    /// Tell the server that a key was pressed. Returns false when there is no connection to do that.
    pub fn signal(&self, name: String) -> bool {
        self.state.borrow().status == Status::Online && self.signals.try_send(name).is_ok()
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.task.abort();
    }
}

static FEEDS: LazyLock<Mutex<HashMap<Link, Weak<Feed>>>> = LazyLock::new(Mutex::default);

/// Join the feed behind a link, connecting if this is the first key to use it.
pub fn open(link: &Link) -> Arc<Feed> {
    let mut feeds = FEEDS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    feeds.retain(|_, feed| feed.strong_count() > 0);
    if let Some(feed) = feeds.get(link).and_then(Weak::upgrade) {
        return feed;
    }
    let (sender, state) = watch::channel(State::default());
    let (signals, waiting) = mpsc::channel(4);
    let task = tokio::spawn(keep_connected(link.clone(), sender, waiting)).abort_handle();
    let feed = Arc::new(Feed { state, signals, task });
    feeds.insert(link.clone(), Arc::downgrade(&feed));
    feed
}

async fn keep_connected(link: Link, sender: watch::Sender<State>, mut signals: mpsc::Receiver<String>) {
    let mut pause = Duration::from_secs(1);
    loop {
        let connected = Instant::now();
        match watch_widget(&link, &sender, &mut signals).await {
            Ok(()) => {
                sender.send_modify(|state| {
                    *state = State { status: Status::Refused, ..State::default() };
                });
                return;
            }
            Err(error) => log::warn!("connection to {} lost: {error}", link.dashboard()),
        }
        sender.send_modify(|state| state.status = Status::Unreachable);
        if connected.elapsed() > Duration::from_secs(30) {
            pause = Duration::from_secs(1);
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(Duration::from_secs(5));
    }
}

/// Follow a widget until the connection breaks (an error) or the server refuses us (`Ok`).
async fn watch_widget(
    link: &Link,
    sender: &watch::Sender<State>,
    signals: &mut mpsc::Receiver<String>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (mut socket, _) = tokio::time::timeout(Duration::from_secs(10), connect_async(link.websocket())).await??;
    let hello = ViewerMessage::Auth { token: link.token.clone(), inline_pictures: true };
    socket.send(Message::text(serde_json::to_string(&hello)?)).await?;

    let mut last_heard = tokio::time::Instant::now();
    loop {
        let message = tokio::select! {
            message = tokio::time::timeout_at(last_heard + SILENCE, socket.next()) => {
                message?.ok_or("the server hung up")??
            }
            Some(name) = signals.recv() => {
                let signal = ViewerMessage::Signal { name };
                socket.send(Message::text(serde_json::to_string(&signal)?)).await?;
                continue;
            }
        };
        last_heard = tokio::time::Instant::now();
        let Message::Text(text) = message else { continue };
        // A newer server may send events we have never heard of. Those are not our problem.
        let Ok(event) = serde_json::from_str::<ViewerEvent>(&text) else { continue };
        if let ViewerEvent::Error { code: ErrorCode::Unauthorized, .. } = event {
            return Ok(());
        }
        sender.send_modify(|state| state.apply(event));
    }
}

impl State {
    fn apply(&mut self, event: ViewerEvent) {
        self.status = Status::Online;
        let now = Instant::now();
        let ago = |age_ms: i64| now.checked_sub(Duration::from_millis(age_ms.max(0) as u64)).unwrap_or(now);
        match event {
            ViewerEvent::Config { widget } => self.widget = Some(Arc::from(widget)),
            ViewerEvent::Recent { points } => {
                self.points.clear();
                for point in points {
                    Point::push(&mut self.points, ago(point.age_ms), point.bpm);
                }
            }
            ViewerEvent::Hr(reading) => {
                let taken = ago(reading.age_ms);
                if self.points.back().is_none_or(|last| taken > last.at) {
                    Point::push(&mut self.points, taken, reading.bpm);
                }
                while self.points.front().is_some_and(|point| point.at.elapsed() > KEEP) {
                    self.points.pop_front();
                }
                match self.reading.as_ref().map(|before| &before.reading) {
                    None => (self.started, self.moved_on) = (Some(now), None),
                    Some(before) => {
                        if before.bpm != reading.bpm {
                            self.changed = Some(now);
                        }
                        if before.zone != reading.zone {
                            self.moved_on = Some(now);
                        }
                    }
                }
                self.reading = Some(TimedReading { taken, reading });
            }
            ViewerEvent::Idle => self.reading = None,
            ViewerEvent::Event { name } => {
                // Names come from whoever has the trigger link, so do not hoard them.
                self.events.retain(|_, at| at.elapsed() < Duration::from_secs(6000));
                if self.events.len() < 100 || self.events.contains_key(&name) {
                    self.events.insert(name, now);
                }
            }
            _ => {}
        }
    }
}
