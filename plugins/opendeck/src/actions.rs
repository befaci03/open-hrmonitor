//! The two actions, and the task behind every visible key.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use hrm_protocol::{Alert, BackgroundKind, Layout, Reading, Zones, is_event_name};
use openaction::{Action, Instance, InstanceId, OpenActionResult, async_trait, get_instance, open_url};
use serde_json::json;
use tokio::sync::watch;
use tokio::task::AbortHandle;

use crate::faces;
use crate::feed::{self, Feed, State, Status};
use crate::link::Link;
use crate::motion::{self, Clock, EPOCH};
use crate::render::{Picture, Scene, is_alive, is_shown, percent, png_url, svg};
use crate::settings::{
    Fit, HeartRateSettings, Offline, Press, WebWidgetSettings, color_or, effective_link, shared_link,
};

const FLASH: Duration = Duration::from_millis(500);
/// Traces scroll in steps of this size. Smoother would only burn CPU for a 72 pixel key.
const SCROLL: Duration = Duration::from_millis(500);
const FLASH_COLOR: &str = "#b3122e";

#[derive(Clone, Debug, PartialEq)]
enum Look {
    HeartRate(HeartRateSettings),
    WebWidget(WebWidgetSettings),
}

impl Look {
    fn own_link(&self) -> &str {
        match self {
            Self::HeartRate(settings) => &settings.link,
            Self::WebWidget(settings) => &settings.link,
        }
    }
}

/// What a key task reacts to.
#[derive(Clone, Debug)]
struct Control {
    look: Look,
    /// Presses and dial turns move this away from the configured value.
    offset: i64,
}

struct Key {
    control: watch::Sender<Control>,
    task: AbortHandle,
}

impl Drop for Key {
    fn drop(&mut self) {
        self.task.abort();
    }
}

static KEYS: LazyLock<Mutex<HashMap<InstanceId, Key>>> = LazyLock::new(Mutex::default);

fn keys() -> std::sync::MutexGuard<'static, HashMap<InstanceId, Key>> {
    KEYS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Start drawing a key, or hand new settings to the task that already does.
fn configure(instance: &Instance, look: Look) {
    let mut keys = keys();
    if let Some(key) = keys.get(&instance.instance_id) {
        key.control.send_modify(|control| *control = Control { look, offset: 0 });
        return;
    }
    let (control, receiver) = watch::channel(Control { look, offset: 0 });
    let task = tokio::spawn(run_key(instance.instance_id.clone(), receiver)).abort_handle();
    keys.insert(instance.instance_id.clone(), Key { control, task });
}

fn forget(instance: &Instance) {
    keys().remove(&instance.instance_id);
}

fn turn(instance: &Instance, steps: i64) {
    if let Some(key) = keys().get(&instance.instance_id) {
        key.control.send_modify(|control| control.offset += steps);
    }
}

async fn press(
    instance: &Instance,
    own_link: &str,
    press: Press,
    press_link: &str,
    signal: &str,
) -> OpenActionResult<()> {
    let link = effective_link(own_link, &shared_link().borrow());
    let target = match press {
        Press::Nothing => return Ok(()),
        Press::NextValue => {
            turn(instance, 1);
            return Ok(());
        }
        Press::OpenDashboard => link.map(|link| link.dashboard()),
        Press::OpenWidget => link.map(|link| link.page()),
        Press::OpenLink => {
            let url = press_link.trim();
            (url.starts_with("https://") || url.starts_with("http://")).then(|| url.to_owned())
        }
        Press::Signal => {
            let name = signal.trim().to_lowercase();
            let sent = is_event_name(&name) && link.is_some_and(|link| feed::open(&link).signal(name));
            return if sent { instance.show_ok().await } else { instance.show_alert().await };
        }
    };
    match target {
        Some(url) => open_url(url).await,
        None => instance.show_alert().await,
    }
}

/// Tell an open property inspector how the connection is doing.
async fn report(instance: &Instance, own_link: &str) -> OpenActionResult<()> {
    let shared = shared_link().borrow().clone();
    let status = match effective_link(own_link, &shared) {
        Some(link) => match feed::open(&link).state.borrow().status {
            Status::Connecting => "connecting",
            Status::Online => "online",
            Status::Unreachable => "unreachable",
            Status::Refused => "refused",
        },
        None if own_link.trim().is_empty() && shared.trim().is_empty() => "missing",
        None => "invalid",
    };
    instance.send_to_property_inspector(json!({ "status": status })).await
}

/// Keep one key up to date until it disappears.
async fn run_key(id: InstanceId, mut control: watch::Receiver<Control>) {
    let mut shared = shared_link();
    let mut connection: Option<(Link, Arc<Feed>, watch::Receiver<State>)> = None;
    let mut drawn = String::new();
    let mut last_beat = Instant::now();
    let mut beats = 0;
    let mut reported = None;

    loop {
        let Some(instance) = get_instance(id.clone()).await else { return };
        let Control { look, offset } = control.borrow_and_update().clone();
        let link = effective_link(look.own_link(), &shared.borrow_and_update());
        if link.as_ref() != connection.as_ref().map(|(link, ..)| link) {
            connection = link.map(|link| {
                let feed = feed::open(&link);
                let state = feed.state.clone();
                (link, feed, state)
            });
        }
        let state = connection.as_mut().map(|(_, _, state)| state.borrow_and_update().clone());

        let status = state.as_ref().map(|state| state.status);
        if reported != Some(status) {
            reported = Some(status);
            let _ = report(&instance, look.own_link()).await;
        }

        let now = Instant::now();
        let bpm = state.as_ref().and_then(|state| state.reading.as_ref()).map(|timed| timed.reading.bpm);
        let period = bpm.map(|bpm| Duration::from_secs_f32(60.0 / f32::from(bpm.max(20))));
        while let Some(period) = period
            && now.duration_since(last_beat) >= period
        {
            // Catch up in whole beats to stay in rhythm, unless there is a long way to go.
            let behind = now.duration_since(last_beat);
            last_beat = if behind > period * 3 { now } else { last_beat + period };
            beats += 1;
        }

        let Drawing { svg: image, flashing, moving } = compose(&look, offset, state.as_ref(), now, (last_beat, beats));
        if image != drawn {
            // Drawing takes a few milliseconds of pure computation, so keep it off the event loop.
            let copy = image.clone();
            if let Ok(Some(url)) = tokio::task::spawn_blocking(move || png_url(&copy)).await {
                if instance.set_image(Some(url), None).await.is_err() {
                    return;
                }
                drawn = image;
            }
        }

        // Wake up when something can change by itself: a beat, a flash, or a reading going stale.
        let mut nap = Duration::from_secs(1);
        if moving {
            nap = motion::STEP.saturating_sub(now.elapsed());
        }
        if flashing {
            nap = nap.min(FLASH / 2);
        }
        let news = async {
            match connection.as_mut() {
                // A feed hangs up once its link is refused. There will be no more news from it, and
                // not waiting here would turn this into a busy loop.
                Some((_, _, state)) => {
                    if state.changed().await.is_err() {
                        std::future::pending::<()>().await;
                    }
                }
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            () = tokio::time::sleep(nap.max(Duration::from_millis(20))) => {}
            () = news => {}
            changed = control.changed() => if changed.is_err() { return },
            _ = shared.changed() => {}
        }
    }
}

/// The current image of a key as SVG, and whether it will change by itself soon.
struct Drawing {
    svg: String,
    flashing: bool,
    moving: bool,
}

fn compose(look: &Look, offset: i64, state: Option<&State>, now: Instant, heart: (Instant, u64)) -> Drawing {
    let notice = |text: &str, background: &str| {
        let (zones, events) = (Zones::default(), HashMap::new());
        let clock = Clock::still(now, &events);
        let scene = Scene { zones: &zones, reading: None, points: &[], now, clock: &clock };
        let layout = faces::message(text, "#ffffff");
        let picture = Picture { background: color_or(background, "#1d1722"), layout: &layout, cover: false, zoom: 1.0 };
        Drawing { svg: svg(&picture, &scene), flashing: false, moving: false }
    };
    let background = match look {
        Look::HeartRate(settings) => &settings.background_color,
        Look::WebWidget(settings) => &settings.background_color,
    };
    let Some(state) = state else { return notice("Paste your\nwidget link\nin settings", background) };
    let widget = match (state.status, &state.widget) {
        (Status::Refused, _) => return notice("This link\nno longer\nworks", background),
        (Status::Unreachable, _) => return notice("Server\nnot found", background),
        (_, None) => return notice("Connecting", background),
        (_, Some(widget)) => widget,
    };
    let scrolled_to = now.checked_sub(remainder(now, SCROLL)).unwrap_or(now);
    let points: Vec<_> = state.points.iter().copied().collect();
    let fresh_for = |seconds: u32| {
        let limit = Duration::from_secs(seconds.into());
        state
            .reading
            .as_ref()
            .filter(|timed| now.saturating_duration_since(timed.taken) <= limit)
            .map(|timed| &timed.reading)
    };
    let clock = |reading: Option<&Reading>, running| Clock {
        now,
        pulse: reading.map(|reading| (reading.bpm, percent(reading, &widget.zones))),
        last_beat: heart.0,
        beats: heart.1,
        started: state.started,
        changed: state.changed,
        moved_on: state.moved_on,
        events: &state.events,
        running,
    };
    let is_moving = |layout: &Layout, clock: &Clock, reading: Option<&Reading>| {
        let turns = layout.background.turn_s > 0
            && matches!(layout.background.kind, BackgroundKind::Linear | BackgroundKind::Conic);
        clock.running
            && (turns
                || layout.elements.iter().any(|element| {
                    is_shown(element, reading, &widget.zones)
                        && (is_alive(element, reading) || motion::is_moving(element, clock))
                }))
    };

    match look {
        Look::HeartRate(settings) => {
            let stale_after = if settings.stale_after_s == 0 { widget.stale_after_s } else { settings.stale_after_s };
            let fresh = fresh_for(stale_after);
            let last = state.reading.as_ref().map(|timed| &timed.reading);
            let reading = match settings.offline {
                Offline::LastReading => fresh.or(last),
                _ => fresh,
            };
            let mut background = faces::background(settings, &widget.zones, reading);
            let layout = match (reading, settings.offline) {
                (None, Offline::Blank) => faces::message("", &settings.text_color),
                (None, Offline::Text) => faces::message(&settings.offline_text, &settings.text_color),
                _ => faces::face(settings, settings.shown.step(offset)),
            };

            let flashing = settings.flash_alerts
                && fresh.is_some_and(|reading| {
                    let own_limits = settings.alert_low != 0 || settings.alert_high != 0;
                    if own_limits {
                        (settings.alert_low != 0 && reading.bpm < settings.alert_low)
                            || (settings.alert_high != 0 && reading.bpm > settings.alert_high)
                    } else {
                        matches!(reading.alert, Some(Alert::Low | Alert::High))
                    }
                });
            if flashing && flash_phase(now) {
                background = FLASH_COLOR.into();
            }
            let clock = clock(fresh, settings.animate);
            let scene = Scene { zones: &widget.zones, reading, points: &points, now: scrolled_to, clock: &clock };
            let picture = Picture { background: &background, layout: &layout, cover: false, zoom: 1.0 };
            Drawing { svg: svg(&picture, &scene), flashing, moving: is_moving(&layout, &clock, reading) }
        }
        Look::WebWidget(settings) => {
            let reading = fresh_for(widget.stale_after_s);
            let blank = faces::message("", "#ffffff");
            let layout = if reading.is_none() && widget.hide_when_offline { &blank } else { &widget.layout };
            let clock = clock(reading, settings.animate && widget.animate);
            let scene = Scene { zones: &widget.zones, reading, points: &points, now: scrolled_to, clock: &clock };
            let picture = Picture {
                background: color_or(&settings.background_color, "#1d1722"),
                layout,
                cover: settings.fit == Fit::Cover,
                zoom: settings.zoom.clamp(20.0, 500.0) / 100.0,
            };
            Drawing { svg: svg(&picture, &scene), flashing: false, moving: is_moving(layout, &clock, reading) }
        }
    }
}

/// How far `now` is into the current step of the given length.
fn remainder(now: Instant, step: Duration) -> Duration {
    let elapsed = now.saturating_duration_since(*EPOCH).as_nanos();
    Duration::from_nanos((elapsed % step.as_nanos()) as u64)
}

/// Alternates between true and false.
fn flash_phase(now: Instant) -> bool {
    remainder(now, FLASH * 2) < FLASH
}

/// Fixed-look key with its own options.
pub struct HeartRate;

#[async_trait]
impl Action for HeartRate {
    const UUID: &'static str = "io.github.befaci03.hrmonitor.heartrate";
    type Settings = HeartRateSettings;

    async fn will_appear(&self, instance: &Instance, settings: &Self::Settings) -> OpenActionResult<()> {
        configure(instance, Look::HeartRate(settings.clone()));
        Ok(())
    }

    async fn will_disappear(&self, instance: &Instance, _: &Self::Settings) -> OpenActionResult<()> {
        forget(instance);
        Ok(())
    }

    async fn did_receive_settings(&self, instance: &Instance, settings: &Self::Settings) -> OpenActionResult<()> {
        configure(instance, Look::HeartRate(settings.clone()));
        report(instance, &settings.link).await
    }

    async fn property_inspector_did_appear(
        &self,
        instance: &Instance,
        settings: &Self::Settings,
    ) -> OpenActionResult<()> {
        report(instance, &settings.link).await
    }

    async fn key_up(&self, instance: &Instance, settings: &Self::Settings) -> OpenActionResult<()> {
        press(instance, &settings.link, settings.press, &settings.press_link, &settings.press_signal).await
    }

    async fn dial_up(&self, instance: &Instance, settings: &Self::Settings) -> OpenActionResult<()> {
        press(instance, &settings.link, settings.press, &settings.press_link, &settings.press_signal).await
    }

    async fn dial_rotate(&self, instance: &Instance, _: &Self::Settings, ticks: i16, _: bool) -> OpenActionResult<()> {
        turn(instance, ticks.into());
        Ok(())
    }
}

/// Mirrors a widget from the dashboard, whatever it looks like.
pub struct WebWidget;

#[async_trait]
impl Action for WebWidget {
    const UUID: &'static str = "io.github.befaci03.hrmonitor.webwidget";
    type Settings = WebWidgetSettings;

    async fn will_appear(&self, instance: &Instance, settings: &Self::Settings) -> OpenActionResult<()> {
        configure(instance, Look::WebWidget(settings.clone()));
        Ok(())
    }

    async fn will_disappear(&self, instance: &Instance, _: &Self::Settings) -> OpenActionResult<()> {
        forget(instance);
        Ok(())
    }

    async fn did_receive_settings(&self, instance: &Instance, settings: &Self::Settings) -> OpenActionResult<()> {
        configure(instance, Look::WebWidget(settings.clone()));
        report(instance, &settings.link).await
    }

    async fn property_inspector_did_appear(
        &self,
        instance: &Instance,
        settings: &Self::Settings,
    ) -> OpenActionResult<()> {
        report(instance, &settings.link).await
    }

    async fn key_up(&self, instance: &Instance, settings: &Self::Settings) -> OpenActionResult<()> {
        press(instance, &settings.link, settings.press, &settings.press_link, &settings.press_signal).await
    }

    async fn dial_up(&self, instance: &Instance, settings: &Self::Settings) -> OpenActionResult<()> {
        press(instance, &settings.link, settings.press, &settings.press_link, &settings.press_signal).await
    }
}

#[cfg(test)]
mod tests {
    use hrm_protocol::WidgetConfig;

    use super::*;

    fn state(bpm: u16, alert: Option<Alert>, age: Duration) -> State {
        let taken = Instant::now().checked_sub(age).unwrap();
        State {
            status: Status::Online,
            widget: Some(Arc::new(WidgetConfig::default().resolve(Zones::default()))),
            reading: Some(feed::TimedReading {
                taken,
                reading: Reading {
                    bpm,
                    zone: 2,
                    alert,
                    age_ms: 0,
                    device_id: 1,
                    min: 61,
                    avg: 99,
                    max: 173,
                    hrv: None,
                    battery: None,
                },
            }),
            points: [feed::Point { at: taken, bpm, beats: 0.0 }].into(),
            ..Default::default()
        }
    }

    fn image(settings: HeartRateSettings, offset: i64, state: &State) -> (String, bool) {
        let drawing = compose(&Look::HeartRate(settings), offset, Some(state), Instant::now(), (Instant::now(), 0));
        (drawing.svg, drawing.flashing)
    }

    #[test]
    fn pressing_steps_through_the_values() {
        let state = state(128, None, Duration::ZERO);
        let settings = HeartRateSettings { label: "Yuki".into(), ..Default::default() };
        let (first, _) = image(settings.clone(), 0, &state);
        assert!(first.contains(">128<") && first.contains(">Yuki<"));
        let (second, _) = image(settings, 1, &state);
        assert!(second.contains(">61<") && second.contains(">Lowest<"));
    }

    #[test]
    fn stale_readings_follow_the_offline_setting() {
        let old = state(128, None, Duration::from_secs(20));
        let shows = |offline| image(HeartRateSettings { offline, ..Default::default() }, 0, &old).0;
        assert!(shows(Offline::Dashes).contains(">--<"));
        assert!(shows(Offline::LastReading).contains(">128<"));
        assert!(shows(Offline::Text).contains(">Offline<"));
        assert!(!shows(Offline::Blank).contains("<text"));
        let patient = HeartRateSettings { stale_after_s: 60, ..Default::default() };
        assert!(image(patient, 0, &old).0.contains(">128<"));
    }

    #[test]
    fn a_keys_own_alert_limits_replace_those_of_the_dashboard() {
        let alerting = state(150, Some(Alert::High), Duration::ZERO);
        assert!(image(HeartRateSettings::default(), 0, &alerting).1);
        assert!(!image(HeartRateSettings { alert_high: 160, ..Default::default() }, 0, &alerting).1);
        assert!(!image(HeartRateSettings { flash_alerts: false, ..Default::default() }, 0, &alerting).1);
    }

    #[test]
    fn mirrored_widgets_hide_like_the_original() {
        let look = Look::WebWidget(WebWidgetSettings::default());
        let show = |state: &State| compose(&look, 0, Some(state), Instant::now(), (Instant::now(), 0)).svg;
        assert!(show(&state(128, None, Duration::ZERO)).contains(">128<"));
        assert!(!show(&state(128, None, Duration::from_secs(20))).contains("<text"));
    }
}
