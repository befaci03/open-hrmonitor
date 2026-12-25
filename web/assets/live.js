import { api } from "./api.js";
import { guarded, h, segmented } from "./dom.js";
import { zoneOf } from "./widget-view.js";

/** Readings older than this are shown, but no longer called live. */
const STALE_MS = 15_000;
const RANGES = [
  [5, "5 min"],
  [10, "10 min"],
  [60, "1 hour"],
  [360, "6 hours"],
  [1440, "24 hours"],
  [10080, "7 days"],
];

export function livePage(main, context, _, signal) {
  const digits = h("strong", { class: "live-bpm" }, "--");
  const heart = h("span", { class: "live-heart", "aria-hidden": "true" }, "♥");
  const zone = h("span", { class: "live-zone" });
  const source = h("span", { class: "live-source" });
  const alert = h("p", { class: "live-alert", role: "alert", hidden: true });
  const canvas = h("canvas", { class: "chart", role: "img", "aria-label": "Heart rate over time" });
  const empty = h("div", { class: "live-empty", hidden: true });
  const stats = h("dl", { class: "stats" });
  const zones = h("div", { class: "zone-share" });

  let minutes = context.settings.default_range_minutes;
  const ranges = RANGES.some(([value]) => value === minutes)
    ? RANGES
    : [...RANGES, [minutes, `${minutes} min`]].sort((a, b) => a[0] - b[0]);
  let history = null;
  let beatTimer;
  let frame;

  main.append(
    h("h1", { class: "visually-hidden" }, "Live heart rate"),
    alert,
    h(
      "section",
      { class: "paper" },
      canvas,
      h("div", { class: "live-now" }, h("div", { class: "live-line" }, heart, digits, h("span", { class: "live-unit" }, "BPM")), zone, source),
      empty,
    ),
    h(
      "section",
      { class: "live-foot" },
      segmented("Time span", ranges, minutes, (picked) => {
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
      ...[["Lowest", history.min], ["Average", history.avg], ["Highest", history.max]].flatMap(([name, value]) => [
        h("div", {}, h("dt", {}, name), h("dd", {}, round(value))),
      ]),
    );
    const total = history.zones.reduce((sum, count) => sum + count, 0);
    zones.replaceChildren();
    if (!total) return;
    const { colors, names } = context.settings.zones;
    const bar = h("div", { class: "zone-bar", role: "img", "aria-label": "Share of readings per effort zone" });
    const legend = h("ul", { class: "zone-legend" });
    history.zones.forEach((count, index) => {
      const share = Math.round((count / total) * 100);
      const segment = h("span");
      segment.style.flexGrow = count;
      segment.style.background = colors[index];
      if (count) bar.append(segment);
      const dot = h("span", { class: "dot" });
      dot.style.background = colors[index];
      legend.append(h("li", {}, dot, names[index], h("b", {}, `${share} %`)));
    });
    zones.append(bar, legend);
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
    else source.textContent = context.devices.length ? "Waiting for a device to start measuring" : "";

    alert.hidden = !(fresh && reading.alert);
    if (!alert.hidden) {
      const { alert_low: low, alert_high: high } = context.settings;
      alert.textContent = reading.alert === "high"
        ? `Your heart rate is above ${high} BPM.`
        : `Your heart rate is below ${low} BPM.`;
    }

    empty.hidden = context.devices.length > 0;
    if (!empty.hidden && !empty.hasChildNodes()) {
      empty.append(
        h("h2", {}, "Nothing is connected yet"),
        h("p", {}, "Pair a watch, band or phone and your heart rate shows up here."),
        h("a", { class: "button button-primary", href: "#/devices" }, "Pair a device"),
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
    frame = requestAnimationFrame(() => drawChart(canvas, points(), minutes, context.settings.zones));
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
  if (seconds < 90) return `${seconds} seconds ago`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 90) return `${minutes} minutes ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 36) return `${hours} hours ago`;
  return `${Math.round(hours / 24)} days ago`;
}

/** Chart paper: 5 mm squares, the pen on the right, BPM on the lines. */
function drawChart(canvas, points, minutes, zones) {
  const ratio = devicePixelRatio || 1;
  const width = canvas.clientWidth;
  const height = canvas.clientHeight;
  if (!width || !height) return;
  canvas.width = Math.round(width * ratio);
  canvas.height = Math.round(height * ratio);
  const context = canvas.getContext("2d");
  context.scale(ratio, ratio);
  const styles = getComputedStyle(canvas);
  const color = (name) => styles.getPropertyValue(name).trim();

  const now = Date.now();
  const span = minutes * 60_000;
  // Leave room for the big number, except on narrow screens where it sits above the chart.
  const right = width - (width > 760 ? 330 : 16);
  const top = width > 760 ? 24 : 176;
  const bottom = height - 32;

  const values = points.map((point) => point.bpm);
  let low = Math.floor((Math.min(...values, 200) - 8) / 10) * 10;
  let high = Math.ceil((Math.max(...values, 0) + 8) / 10) * 10;
  if (!values.length) [low, high] = [50, 130];
  while (high - low < 40) {
    low -= 10;
    high += 10;
  }
  const x = (ts) => right - ((now - ts) / span) * right;
  const y = (bpm) => bottom - ((bpm - low) / (high - low)) * (bottom - top);

  const step = (bottom - top) / ((high - low) / 10);
  const fine = step / Math.max(1, Math.round(step / 9));
  context.lineWidth = 1;
  grid(fine, color("--grid-fine"));
  grid(step, color("--grid"));

  function grid(size, stroke) {
    context.strokeStyle = stroke;
    context.beginPath();
    for (let line = bottom % size; line < height; line += size) {
      context.moveTo(0, Math.round(line) + 0.5);
      context.lineTo(width, Math.round(line) + 0.5);
    }
    // The paper moves with time, as it would under a real pen.
    const shift = ((now / span) * right) % size;
    for (let line = right - shift; line > -size; line -= size) vertical(line);
    for (let line = right - shift + size; line < width; line += size) vertical(line);
    context.stroke();
  }
  function vertical(position) {
    context.moveTo(Math.round(position) + 0.5, 0);
    context.lineTo(Math.round(position) + 0.5, height);
  }

  context.font = "600 13px Archivo, sans-serif";
  context.fillStyle = color("--ink-soft");
  context.textBaseline = "middle";
  const every = step < 26 ? 20 : 10;
  for (let bpm = Math.ceil(low / every) * every; bpm <= high; bpm += every) {
    label(String(bpm), 10, y(bpm));
  }
  function label(text, left, middle) {
    context.fillStyle = color("--paper");
    context.fillRect(left - 3, middle - 9, context.measureText(text).width + 6, 18);
    context.fillStyle = color("--ink-soft");
    context.fillText(text, left, middle + 1);
  }
  const marks = width > 760 ? 5 : 3;
  for (let mark = 1; mark < marks; mark++) {
    const ts = now - (span * (marks - mark)) / marks;
    const options = minutes > 1440 ? { weekday: "short", hour: "2-digit" } : { hour: "2-digit", minute: "2-digit" };
    label(new Date(ts).toLocaleTimeString("en-GB", options), x(ts), height - 14);
  }

  if (!points.length) return;
  // Longer pauses than this are gaps, not lines. Scales with how coarse the summary is.
  const gap = Math.max(120_000, (span / 600) * 4);

  // Spread between lowest and highest reading, where the server summarised several of them.
  context.fillStyle = color("--spread");
  for (const point of points) {
    if (point.max - point.min > 1) {
      const top = y(point.max);
      context.fillRect(x(point.ts) - 1, top, Math.max(2, right / 600 + 0.5), y(point.min) - top);
    }
  }

  context.lineWidth = 2.5;
  context.lineJoin = "round";
  context.lineCap = "round";
  context.strokeStyle = color("--pen");
  context.beginPath();
  let previous;
  for (const point of points) {
    if (previous && point.ts - previous.ts <= gap) context.lineTo(x(point.ts), y(point.bpm));
    else context.moveTo(x(point.ts), y(point.bpm));
    previous = point;
  }
  context.stroke();

  if (now - previous.ts < STALE_MS) {
    context.fillStyle = zones.colors[zoneOf(previous.bpm, zones) - 1];
    context.beginPath();
    context.arc(x(previous.ts), y(previous.bpm), 6, 0, Math.PI * 2);
    context.fill();
  }
}
