import { api } from "./api.js";
import { chartReader, drawChart, nearest, timeOf, zoneShare } from "./chart.js";
import { guarded, h, segmented } from "./dom.js";
import { plural, t } from "./i18n.js";
import { zoneOf } from "./widget-view.js";

/** Readings older than this are shown, but no longer called live. */
const STALE_MS = 15_000;
const RANGES = [
  [5, t("5 min")],
  [10, t("10 min")],
  [60, t("1 hour")],
  [360, t("6 hours")],
  [1440, t("24 hours")],
  [10080, t("7 days")],
];

export function livePage(main, context, _, signal) {
  const digits = h("strong", { class: "live-bpm" }, "--");
  const heart = h("span", { class: "live-heart", "aria-hidden": "true" }, "♥");
  const zone = h("span", { class: "live-zone" });
  const source = h("span", { class: "live-source" });
  const alert = h("p", { class: "live-alert", role: "alert", hidden: true });
  const canvas = h("canvas", { class: "chart", role: "img", "aria-label": t("Heart rate over time") });
  const empty = h("div", { class: "live-empty", hidden: true });
  const stats = h("dl", { class: "stats" });
  const zones = h("div", { class: "zone-share" });
  // Only for sensors that send single beats.
  const variability = h("div", { hidden: true, title: t("How much the time between two beats varies (RMSSD)") }, h("dt", {}, t("Variability")), h("dd"));

  let minutes = context.settings.default_range_minutes;
  const ranges = RANGES.some(([value]) => value === minutes)
    ? RANGES
    : [...RANGES, [minutes, t`${minutes} min`]].sort((a, b) => a[0] - b[0]);
  let history = null;
  let beatTimer;
  let frame;
  let shown = [];
  let scale;
  const reader = chartReader(canvas, () => scale, (ts, reach) => {
    const point = nearest(shown, ts, reach);
    const options = minutes > 1440 ? { weekday: "short", hour: "2-digit", minute: "2-digit" } : { hour: "2-digit", minute: "2-digit", second: "2-digit" };
    return point && { ...point, text: `${timeOf(point.ts, context.settings, options)}, ${Math.round(point.bpm)} BPM` };
  });

  main.append(
    h("h1", { class: "visually-hidden" }, t("Live heart rate")),
    alert,
    h(
      "section",
      { class: "paper" },
      canvas,
      reader,
      h("div", { class: "live-now" }, h("div", { class: "live-line" }, heart, digits, h("span", { class: "live-unit" }, "BPM")), zone, source),
      empty,
    ),
    h(
      "section",
      { class: "live-foot" },
      segmented(t("Time span"), ranges, minutes, (picked) => {
        minutes = Number(picked);
        load();
      }),
      stats,
      zones,
    ),
  );

  const load = guarded(async () => {
    const asked = minutes;
    const result = await api.get(`/history?minutes=${asked}`);
    // A slower answer to an earlier click must not win.
    if (asked !== minutes || signal.aborted) return;
    history = result;
    showStats();
    draw();
  });

  /** Beyond a few minutes the server's summary is used; live readings are added at the end. */
  function points() {
    const from = Date.now() - minutes * 60_000;
    const recent = context.recent.filter((point) => point.ts >= from);
    const firstLive = recent[0]?.ts ?? Infinity;
    const older = (history?.points ?? [])
      .filter((point) => point.ts >= from && point.ts < firstLive)
      .map((point) => ({ ts: point.ts, bpm: point.avg, min: point.min, max: point.max }));
    return [...older, ...recent];
  }

  function showStats() {
    const round = (value) => (value === null ? "--" : Math.round(value));
    stats.replaceChildren(
      ...[[t("Lowest"), history.min], [t("Average"), history.avg], [t("Highest"), history.max]].map(([name, value]) =>
        h("div", {}, h("dt", {}, name), h("dd", {}, round(value)))),
      variability,
    );
    zones.replaceChildren(...zoneShare(history.zones, context.settings.zones, (_, share) => `${share} %`));
  }

  function showNow() {
    const reading = context.currentReading();
    const fresh = reading && reading.age_ms < STALE_MS;
    const { colors, names } = context.settings.zones;
    digits.textContent = reading ? reading.bpm : "--";
    main.classList.toggle("is-stale", !fresh);
    zone.textContent = reading ? names[reading.zone - 1] : "";
    main.style.setProperty("--zone", reading ? colors[reading.zone - 1] : "var(--ink-soft)");
    if (reading && fresh) source.textContent = context.deviceName(reading.device_id);
    else if (reading) source.textContent = `${context.deviceName(reading.device_id)}, ${ago(reading.age_ms)}`;
    else source.textContent = context.devices.length ? t("Waiting for a device to start measuring") : "";

    variability.hidden = !(fresh && reading.hrv);
    if (!variability.hidden) variability.lastChild.replaceChildren(String(reading.hrv), h("small", {}, " ms"));

    alert.hidden = !(fresh && reading.alert);
    if (!alert.hidden) {
      const { alert_low: low, alert_high: high } = context.settings;
      alert.textContent = reading.alert === "high"
        ? t`Your heart rate is above ${high} BPM.`
        : t`Your heart rate is below ${low} BPM.`;
    }

    empty.hidden = context.devices.length > 0;
    if (!empty.hidden && !empty.hasChildNodes()) {
      empty.append(
        h("h2", {}, t("Nothing is connected yet")),
        h("p", {}, t("Pair a watch, band or phone and your heart rate shows up here.")),
        h("a", { class: "button button-primary", href: "#/devices" }, t("Pair a device")),
      );
    }
    if (fresh && !beatTimer) beat();
  }

  function beat() {
    beatTimer = undefined;
    const reading = context.currentReading();
    if (!reading || reading.age_ms >= STALE_MS) return;
    beatTimer = setTimeout(beat, 60_000 / reading.bpm);
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    heart.animate([{ transform: "scale(1)" }, { transform: "scale(1.2)", offset: 0.3 }, { transform: "scale(1)" }], { duration: 320 });
  }

  function draw() {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => {
      const { settings } = context;
      const now = Date.now();
      const span = minutes * 60_000;
      const width = canvas.clientWidth;
      const wide = width > 760;
      const count = wide ? 5 : 3;
      const options = minutes > 1440 ? { weekday: "short", hour: "2-digit" } : undefined;
      const marks = Array.from({ length: count - 1 }, (_, index) => now - (span * (count - 1 - index)) / count);
      shown = points();
      const last = shown.at(-1);
      scale = drawChart(canvas, {
        series: [{ points: shown }],
        from: now - span,
        to: now,
        // Leave room for the big number, except on narrow screens where it sits above the chart.
        right: width - (wide ? 330 : 16),
        top: wide ? 24 : 176,
        marks: marks.map((ts) => ({ ts, text: timeOf(ts, settings, options) })),
        dot: last && now - last.ts < STALE_MS && { ...last, color: settings.zones.colors[zoneOf(last.bpm, settings.zones) - 1] },
      });
    });
  }

  const refresh = () => {
    showNow();
    draw();
  };
  for (const type of ["hr", "idle", "recent", "devices", "settings"]) context.addEventListener(type, refresh, { signal });
  context.addEventListener("reconnected", load, { signal });
  const observer = new ResizeObserver(draw);
  observer.observe(canvas);
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", draw, { signal });
  const clock = setInterval(refresh, 1000);
  // Short spans change by the second, long ones hardly at all.
  let ticks = 0;
  const reload = setInterval(() => (minutes <= 60 || ++ticks % 6 === 0) && load(), 5000);
  refresh();
  load();

  return () => {
    clearInterval(clock);
    clearInterval(reload);
    clearTimeout(beatTimer);
    cancelAnimationFrame(frame);
    observer.disconnect();
  };
}

export function ago(ms) {
  const seconds = Math.round(ms / 1000);
  if (seconds < 3) return t("just now");
  if (seconds < 90) return plural(seconds, "{0} second ago", "{0} seconds ago");
  const minutes = Math.round(seconds / 60);
  if (minutes < 90) return plural(minutes, "{0} minute ago", "{0} minutes ago");
  const hours = Math.round(minutes / 60);
  if (hours < 36) return plural(hours, "{0} hour ago", "{0} hours ago");
  return plural(Math.round(hours / 24), "{0} day ago", "{0} days ago");
}
