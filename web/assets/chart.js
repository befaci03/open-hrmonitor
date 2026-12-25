import { h } from "./dom.js";
import { locale, t } from "./i18n.js";

/** Time of day and dates, the way the settings ask for them. */
export function timeOf(ts, settings, options = { hour: "2-digit", minute: "2-digit" }) {
  return new Date(ts).toLocaleTimeString(locale, { ...options, hour12: settings.clock_12h });
}

/** 95 seconds as "1 min 35 s". The larger the span, the coarser the text. */
export function spanOf(ms) {
  const seconds = Math.round(ms / 1000);
  if (seconds < 60) return t`${seconds} s`;
  if (seconds < 600 && seconds % 60) return t`${Math.floor(seconds / 60)} min ${seconds % 60} s`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return t`${minutes} min`;
  const hours = Math.floor(minutes / 60);
  return minutes % 60 ? t`${hours} h ${minutes % 60} min` : t`${hours} h`;
}

const STEPS = [1, 2, 5, 10, 15, 30, 60, 120, 180, 360, 720].map((minutes) => minutes * 60_000);

/** Round times between two others, at most `most` of them. With `isClock`, they are round on the wall clock. */
export function roundTimes(from, to, most, isClock) {
  const step = STEPS.find((size) => (to - from) / size <= most) ?? STEPS.at(-1);
  const shift = isClock ? new Date(from).getTimezoneOffset() * 60_000 : 0;
  const times = [];
  for (let ts = Math.ceil((from - shift) / step) * step + shift; ts < to; ts += step) times.push(ts);
  return times;
}

/** What the server summarised, as points for a chart. */
export const pointsOf = (history) => history.points.map(({ ts, avg, min, max }) => ({ ts, bpm: avg, min, max }));

/**
 * Chart paper: 5 mm squares, BPM on the lines. `series` are lists of `{ ts, bpm, min?, max? }` with a
 * color, `marks` are times with a text. Returns how to turn a position into a time and back.
 */
export function drawChart(canvas, { series, from, to, right, top = 24, marks = [], dot }) {
  const ratio = devicePixelRatio || 1;
  const width = canvas.clientWidth;
  const height = canvas.clientHeight;
  if (!width || !height) return null;
  canvas.width = Math.round(width * ratio);
  canvas.height = Math.round(height * ratio);
  const context = canvas.getContext("2d");
  context.scale(ratio, ratio);
  const styles = getComputedStyle(canvas);
  const color = (name) => styles.getPropertyValue(name).trim();

  right ??= width - 16;
  const bottom = height - 32;
  const span = to - from;
  const all = series.flatMap(({ points }) => points);
  let low = 50;
  let high = 130;
  if (all.length) {
    const reduce = (pick, start, key) => all.reduce((best, point) => pick(best, point[key] ?? point.bpm), start);
    low = Math.floor((reduce(Math.min, 200, "min") - 8) / 10) * 10;
    high = Math.ceil((reduce(Math.max, 0, "max") + 8) / 10) * 10;
  }
  while (high - low < 40) {
    low -= 10;
    high += 10;
  }
  const x = (ts) => right - ((to - ts) / span) * right;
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
    const shift = ((to / span) * right) % size;
    for (let line = right - shift; line > -size; line -= size) vertical(line);
    for (let line = right - shift + size; line < width; line += size) vertical(line);
    context.stroke();
  }
  function vertical(position) {
    context.moveTo(Math.round(position) + 0.5, 0);
    context.lineTo(Math.round(position) + 0.5, height);
  }

  context.font = "600 13px Archivo, sans-serif";
  context.textBaseline = "middle";
  const every = step < 13 ? 40 : step < 26 ? 20 : 10;
  for (let bpm = Math.ceil(low / every) * every; bpm <= high; bpm += every) label(String(bpm), 10, y(bpm));
  for (const { ts, text } of marks) {
    const left = x(ts);
    if (left > 44 && left + context.measureText(text).width < width) label(text, left, height - 14);
  }
  function label(text, left, middle) {
    context.fillStyle = color("--paper");
    context.fillRect(left - 3, middle - 9, context.measureText(text).width + 6, 18);
    context.fillStyle = color("--ink-soft");
    context.fillText(text, left, middle + 1);
  }

  // Longer pauses than this are gaps, not lines. Scales with how coarse the summary is.
  const gap = Math.max(120_000, (span / 600) * 4);
  context.lineWidth = 2.5;
  context.lineJoin = "round";
  context.lineCap = "round";
  for (const { points, color: name = "--pen", spread = true } of series) {
    // Between lowest and highest reading, where the server summarised several of them.
    context.fillStyle = color("--spread");
    for (const point of spread ? points : []) {
      if (point.max - point.min <= 1) continue;
      const above = y(point.max);
      context.fillRect(x(point.ts) - 1, above, Math.max(2, right / 600 + 0.5), y(point.min) - above);
    }
    context.strokeStyle = color(name);
    context.beginPath();
    let previous;
    for (const point of points) {
      if (previous && point.ts - previous.ts <= gap) context.lineTo(x(point.ts), y(point.bpm));
      else {
        context.moveTo(x(point.ts), y(point.bpm));
        // A lone reading would be invisible without a length.
        context.lineTo(x(point.ts) + 0.1, y(point.bpm));
      }
      previous = point;
    }
    context.stroke();
  }
  if (dot) {
    context.fillStyle = dot.color;
    context.beginPath();
    context.arc(x(dot.ts), y(dot.bpm), 6, 0, Math.PI * 2);
    context.fill();
  }
  return { x, y, time: (left) => to - ((right - left) / right) * span, reach: Math.max(gap, (span / right) * 12) };
}

/** Point at a chart to read it. `look(time, reach)` returns `{ ts, bpm, text }`, or nothing. */
export function chartReader(canvas, scale, look) {
  const line = h("div", { class: "reader-line", hidden: true });
  const tip = h("p", { class: "reader-tip", hidden: true });
  const hide = () => { line.hidden = tip.hidden = true; };
  canvas.addEventListener("pointermove", (event) => {
    const { x, y, time, reach } = scale() ?? {};
    const found = x && look(time(event.offsetX), reach);
    if (!found) return hide();
    line.hidden = tip.hidden = false;
    tip.textContent = found.text;
    const left = x(found.ts);
    line.style.left = `${left}px`;
    tip.style.top = `${Math.max(8, y(found.bpm) - 48)}px`;
    tip.style.left = `${Math.min(Math.max(left, tip.offsetWidth / 2 + 6), canvas.clientWidth - tip.offsetWidth / 2 - 6)}px`;
  });
  canvas.addEventListener("pointerleave", hide);
  return [line, tip];
}

/** The point closest to a time, if there is one within reach. */
export function nearest(points, ts, reach) {
  let low = 0;
  let high = points.length - 1;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (points[middle].ts < ts) low = middle + 1;
    else high = middle;
  }
  const best = [points[low - 1], points[low]].filter(Boolean).sort((a, b) => Math.abs(a.ts - ts) - Math.abs(b.ts - ts))[0];
  return best && Math.abs(best.ts - ts) <= reach ? best : null;
}

/** Share of each effort zone as a bar with a legend. `text(amount, share)` says how to show an amount. */
export function zoneShare(amounts, zones, text) {
  const total = amounts.reduce((sum, amount) => sum + amount, 0);
  if (!total) return [];
  const bar = h("div", { class: "zone-bar", role: "img", "aria-label": t("Share of each effort zone") });
  const legend = h("ul", { class: "zone-legend" });
  amounts.forEach((amount, index) => {
    const segment = h("span");
    segment.style.flexGrow = amount / total;
    segment.style.background = zones.colors[index];
    if (amount) bar.append(segment);
    const dot = h("span", { class: "dot" });
    dot.style.background = zones.colors[index];
    legend.append(h("li", {}, dot, zones.names[index], h("b", {}, text(amount, Math.round((amount / total) * 100)))));
  });
  return [bar, legend];
}
