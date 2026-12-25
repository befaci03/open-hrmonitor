/**
 * Draws a widget. Used by the page OBS loads and by the previews in the dashboard.
 * The OpenDeck plugin has a Rust twin of the drawing code in plugins/opendeck/src/render.rs:
 * keep the two in step.
 */

import { Motion } from "./motion.js";

const SVG = "http://www.w3.org/2000/svg";
const HEART = "M50 94C20 70 2 51 2 30 2 14 14 3 28 3c10 0 18 5 22 14C54 8 62 3 72 3c14 0 26 11 26 27 0 21-18 40-48 64Z";
const TRACE_GAP_MS = 120_000;
const KEEP_MS = 300_000;

function svg(tag, attributes = {}, ...children) {
  const element = document.createElementNS(SVG, tag);
  for (const [key, value] of Object.entries(attributes)) element.setAttribute(key, value);
  element.append(...children);
  return element;
}

/** Effort zone of a heart rate, from 1 to 5. */
export function zoneOf(bpm, { max_hr: max, limits }) {
  return 1 + limits.filter((limit) => (bpm / max) * 100 >= limit).length;
}

const clamp = (value, low, high) => Math.min(high, Math.max(low, value));

/** Shared by layouts and by the page: everything a placeholder can stand for. */
export function describe(reading, zones) {
  return {
    ...reading,
    zone_name: zones.names[reading.zone - 1],
    zone_color: zones.colors[reading.zone - 1],
    percent: Math.round((reading.bpm / zones.max_hr) * 100),
  };
}

function fillText(template, values) {
  return template.replace(/\{(bpm|min|avg|max|zone|zone_name|percent)\}/g, (_, key) => values?.[key] ?? "--");
}

/** Each drawer builds its nodes once and returns a function that brings them up to date. */
const drawers = {
  text(element, group) {
    const { w, h: height, size } = element;
    const anchor = { left: "start", center: "middle", right: "end" }[element.align];
    const x = { left: 0, center: w / 2, right: w }[element.align];
    const node = svg("text", {
      x,
      // Half the cap height of Archivo below the middle puts digits in the optical center.
      y: height / 2 + size * 0.343,
      "text-anchor": anchor,
    });
    node.style.font = `${element.weight} ${size}px "${element.font}", Archivo, sans-serif`;
    node.style.fontStretch = `${element.stretch}%`;
    node.style.fontVariantNumeric = "tabular-nums lining-nums";
    group.append(node);
    return ({ values, color }) => {
      node.textContent = fillText(element.text, values);
      node.setAttribute("fill", color);
    };
  },

  heart(element, group) {
    if (element.url) return drawers.image(element, group);
    const node = svg("path", { d: HEART, transform: `scale(${element.w / 100} ${element.h / 96})` });
    group.append(node);
    return ({ color }) => node.setAttribute("fill", color);
  },

  box(element, group) {
    const { w, h: height } = element;
    const node = svg("rect", { width: w, height, rx: Math.min(element.radius, w / 2, height / 2) });
    group.append(node);
    return ({ color }) => node.setAttribute("fill", color);
  },

  image(element, group) {
    if (!element.url) return () => {};
    const node = svg("image", { width: element.w, height: element.h, href: element.url });
    if (element.radius > 0) node.style.clipPath = `inset(0 round ${element.radius}px)`;
    group.append(node);
    return () => {};
  },

  ring(element, group) {
    const { w, h: height, stroke } = element;
    const r = Math.max(1, (Math.min(w, height) - stroke) / 2);
    const round = 2 * Math.PI * r;
    const circle = () => svg("circle", {
      cx: w / 2,
      cy: height / 2,
      r,
      fill: "none",
      "stroke-width": stroke,
      "stroke-linecap": "round",
      transform: `rotate(135 ${w / 2} ${height / 2})`,
    });
    const track = circle();
    track.setAttribute("stroke-dasharray", `${round * 0.75} ${round}`);
    track.setAttribute("opacity", 0.22);
    const arc = circle();
    arc.style.transition = "stroke-dasharray 0.5s, stroke 0.5s";
    group.append(track, arc);
    return ({ color, fraction }) => {
      track.setAttribute("stroke", color);
      arc.setAttribute("stroke", color);
      arc.setAttribute("stroke-dasharray", `${round * 0.75 * fraction} ${round}`);
      // A round cap would leave a dot behind on an empty gauge.
      arc.setAttribute("visibility", fraction > 0 ? "visible" : "hidden");
    };
  },

  bar(element, group) {
    const { w, h: height } = element;
    const rx = Math.min(element.radius, w / 2, height / 2);
    const track = svg("rect", { width: w, height, rx, opacity: 0.22 });
    const fill = svg("rect", { width: w, height, rx });
    group.append(track, fill);
    return ({ color, fraction }) => {
      track.setAttribute("fill", color);
      fill.setAttribute("fill", color);
      const upright = height > w;
      fill.setAttribute("width", upright ? w : w * fraction);
      fill.setAttribute("height", upright ? height * fraction : height);
      fill.setAttribute("y", upright ? height * (1 - fraction) : 0);
    };
  },

  zones(element, group, zones) {
    const { w, h: height } = element;
    const gap = Math.min(6, w / 40);
    const width = (w - gap * 4) / 5;
    const segments = zones.colors.map((color, index) => {
      const rx = Math.min(element.radius, width / 2, height / 2);
      return svg("rect", { x: index * (width + gap), width, height, rx, fill: color });
    });
    group.append(...segments);
    return ({ values }) => {
      segments.forEach((segment, index) => {
        segment.setAttribute("opacity", values?.zone === index + 1 ? 1 : 0.28);
      });
    };
  },

  trace(element, group, zones) {
    const { w, h: height, stroke, chart } = element;
    const labels = element.labels && chart !== "ecg";
    const left = labels ? element.size * 2 : 0;
    const box = { left, width: Math.max(1, w - left), height, margin: stroke * 1.3 };

    if (element.grid) group.append(svg("path", { d: gridPath(box), class: "ink-stroke", fill: "none", opacity: 0.25, "stroke-width": Math.max(1, stroke / 4) }));
    const numbers = labels ? ["high", "low"].map((key) => {
      const node = svg("text", {
        x: left - element.size * 0.4,
        y: key === "high" ? element.size * 0.75 : height - element.size * 0.05,
        "text-anchor": "end",
        opacity: 0.8,
      });
      node.style.font = `600 ${element.size}px "${element.font}", Archivo, sans-serif`;
      node.style.fontVariantNumeric = "tabular-nums lining-nums";
      return node;
    }) : [];
    const area = svg("path", { opacity: 0.25 });
    const line = svg("path", { fill: "none", "stroke-width": stroke, "stroke-linecap": "round", "stroke-linejoin": "round" });
    const bars = svg("g");
    const pen = svg("circle", { r: box.margin });
    group.append(...numbers, area, line, bars, pen);

    const draw = ({ values, color, points, now }) => {
      for (const node of group.querySelectorAll(".ink-stroke")) node.setAttribute("stroke", color);
      for (const node of [...numbers, area, pen]) node.setAttribute("fill", color);
      line.setAttribute("stroke", color);

      const span = element.seconds * 1000;
      const visible = points.filter((point) => now - point.ts <= span);
      const [low, high] = rangeOf(element, visible, zones);
      const y = (bpm) => clamp(box.margin + (1 - (bpm - low) / (high - low)) * (height - 2 * box.margin), box.margin, height - box.margin);
      const x = (ts) => left + box.margin + (1 - (now - ts) / span) * (box.width - 2 * box.margin);
      if (labels) [high, low].forEach((bpm, index) => { numbers[index].textContent = visible.length ? Math.round(bpm) : ""; });

      let runs = [];
      if (chart === "bars") {
        bars.replaceChildren(...barsOf(visible, now, span, box, stroke).map(({ left: at, width, bpm }) => {
          const top = Math.min(y(bpm), height - 2);
          const fill = element.zone_color && values ? zones.colors[zoneOf(bpm, zones) - 1] : color;
          return svg("rect", { x: at, y: top, width, height: height - top, rx: Math.min(element.radius, width / 2), fill });
        }));
      } else if (chart === "ecg") {
        const middle = height * 0.7;
        const tall = height * 0.7 - box.margin;
        runs = [ecgOf(points, now, span).map(([ts, volt]) => [x(ts), middle - volt * tall])];
      } else {
        runs = runsOf(visible).map((run) => run.map((point) => [x(point.ts), y(point.bpm)]));
      }
      const path = (run) => run.map(([px, py], index) => `${index ? "L" : "M"}${px.toFixed(1)} ${py.toFixed(1)}`).join("");
      line.setAttribute("d", runs.map(path).join(""));
      area.setAttribute("d", chart === "area"
        ? runs.map((run) => `${path(run)}L${run.at(-1)[0].toFixed(1)} ${height}L${run[0][0].toFixed(1)} ${height}Z`).join("")
        : "");
      const end = runs.at(-1)?.at(-1);
      pen.setAttribute("visibility", end ? "visible" : "hidden");
      if (end) {
        pen.setAttribute("cx", end[0]);
        pen.setAttribute("cy", end[1]);
      }
    };
    draw.moving = true;
    return draw;
  },
};

function gridPath({ left, width, height }) {
  const across = [0, 1, 2, 3, 4].map((row) => `M${left} ${(height * row) / 4}h${width}`);
  const down = [0, 1, 2, 3, 4, 5, 6].map((column) => `M${left + (width * column) / 6} 0v${height}`);
  return [...across, ...down].join("");
}

/** Lowest and highest heart rate a chart has room for. */
function rangeOf(element, points, zones) {
  if (element.fixed_range) return [element.min, Math.max(element.min + 1, element.max || zones.max_hr)];
  if (!points.length) return [0, 1];
  const low = Math.min(...points.map((point) => point.bpm));
  const high = Math.max(...points.map((point) => point.bpm));
  // Do not blow up a resting heart's tiny variations into a mountain range.
  const spare = Math.max(0, 24 - (high - low)) / 2;
  return [low - spare, high + spare];
}

/** Split readings where nothing was measured for a while. */
function runsOf(points) {
  const runs = [];
  points.forEach((point, index) => {
    if (index && point.ts - points[index - 1].ts <= TRACE_GAP_MS) runs.at(-1).push(point);
    else runs.push([point]);
  });
  return runs;
}

/** Average readings per bar. Bars belong to fixed stretches of time, so they step instead of wobble. */
function barsOf(points, now, span, { left, width }, thickness) {
  const wide = Math.max(1, thickness);
  const slot = wide * 1.5;
  const count = Math.max(1, Math.floor(width / slot));
  const length = span / count;
  const latest = Math.floor(now / length);
  const buckets = new Map();
  for (const { ts, bpm } of points) {
    const bucket = latest - Math.floor(ts / length);
    if (bucket >= count) continue;
    const sums = buckets.get(bucket) ?? [0, 0];
    buckets.set(bucket, [sums[0] + bpm, sums[1] + 1]);
  }
  return [...buckets].map(([bucket, [sum, readings]]) => ({ left: left + width - bucket * slot - wide, width: wide, bpm: sum / readings }));
}

/** One heartbeat as [part of the beat, height]. For looks only, not taken from a real ECG. */
const ECG = [[0, 0], [0.1, 0], [0.16, 0.12], [0.22, 0], [0.27, 0], [0.29, -0.1], [0.32, 1], [0.355, -0.28], [0.38, 0], [0.5, 0.03], [0.6, 0.22], [0.7, 0], [1, 0]];

function voltAt(phase) {
  const next = ECG.findIndex(([at]) => at > phase);
  if (next < 1) return 0;
  const [[from, low], [to, high]] = [ECG[next - 1], ECG[next]];
  return low + ((phase - from) / (to - from)) * (high - low);
}

/** Draw as many beats as the heart rate says there were. Points carry the beats counted so far. */
function ecgOf(points, now, span) {
  const start = now - span;
  const out = [];
  points.forEach((point, index) => {
    const from = Math.max(point.ts, start);
    const to = Math.max(from, Math.min(now, points[index + 1]?.ts ?? now));
    if (to <= start || to === from) return;
    const beatMs = 60_000 / point.bpm;
    const beatsAt = (ts) => point.beats + (ts - point.ts) / beatMs;
    const [first, last] = [beatsAt(from), beatsAt(to)];
    out.push([from, voltAt(first % 1)]);
    for (let beat = Math.floor(first); beat <= last; beat++) {
      for (const [at, volt] of ECG) {
        if (beat + at > first && beat + at < last) out.push([point.ts + (beat + at - point.beats) * beatMs, volt]);
      }
    }
    if (index === points.length - 1) out.push([to, voltAt(last % 1)]);
  });
  return out;
}

/** Add a reading to a list, counting how many times the heart has beaten since the first one. */
function addPoint(points, ts, bpm) {
  const last = points.at(-1);
  points.push({ ts, bpm, beats: last ? last.beats + ((ts - last.ts) * last.bpm) / 60_000 : 0 });
}

export class WidgetView {
  #host;
  #widget = null;
  #root = null;
  #updaters = [];
  #motions = [];
  #frame = null;
  #frameReady = false;
  #points = [];
  #values = null;
  #staleTimer;
  #beatTimer;
  #ticker;
  #onCodeError;

  constructor(host, { onCodeError } = {}) {
    this.#host = host;
    this.#onCodeError = onCodeError;
    addEventListener("message", this.#onMessage);
  }

  destroy() {
    removeEventListener("message", this.#onMessage);
    this.#stopTimers();
    this.#host.replaceChildren();
  }

  /** Show another widget, or the same one after an edit. Readings carry over. */
  setWidget(widget) {
    const sameCode = this.#frame && widget.code
      && JSON.stringify([widget.code, widget.zones]) === JSON.stringify([this.#widget.code, this.#widget.zones]);
    this.#widget = widget;
    if (!sameCode) {
      this.#frame = null;
      this.#root = null;
      if (widget.code) this.#buildFrame();
      else this.#buildLayout();
    }
    if (this.#values) this.#values = describe(this.#values, widget.zones);
    this.#update();
  }

  setRecent(points) {
    const now = Date.now();
    this.#points = [];
    for (const point of points) addPoint(this.#points, now - point.age_ms, point.bpm);
    this.#update();
  }

  setReading(reading) {
    const now = Date.now();
    const ts = now - reading.age_ms;
    if (!this.#points.length || ts > this.#points.at(-1).ts) addPoint(this.#points, ts, reading.bpm);
    while (this.#points.length && now - this.#points[0].ts > KEEP_MS) this.#points.shift();

    clearTimeout(this.#staleTimer);
    const left = (this.#widget?.stale_after_s ?? 15) * 1000 - reading.age_ms;
    if (left <= 0) {
      this.setIdle();
      return;
    }
    this.#staleTimer = setTimeout(() => this.setIdle(), left);
    this.#values = this.#widget ? describe(reading, this.#widget.zones) : reading;
    this.#update();
    if (!this.#beatTimer) this.#beat();
  }

  /** Play the animations that wait for this event. */
  trigger(name) {
    this.#post({ type: "event", name });
    for (const motion of this.#motions) motion.trigger(name);
  }

  setIdle() {
    this.#values = null;
    clearTimeout(this.#staleTimer);
    clearTimeout(this.#beatTimer);
    this.#beatTimer = undefined;
    this.#update();
  }

  #stopTimers() {
    clearTimeout(this.#staleTimer);
    clearTimeout(this.#beatTimer);
    clearInterval(this.#ticker);
    this.#beatTimer = undefined;
    this.#stopMotions();
  }

  #stopMotions() {
    for (const motion of this.#motions) motion.stop();
    this.#motions = [];
  }

  #buildLayout() {
    const { layout, zones, animate } = this.#widget;
    this.#root = svg("svg", { viewBox: `0 0 ${layout.width} ${layout.height}`, class: "widget" });
    this.#stopMotions();
    const pulse = () => ({ bpm: this.#values?.bpm ?? null, percent: this.#values?.percent ?? null });
    this.#updaters = layout.elements.map((element) => {
      const { x, y, w, h: height } = element;
      const group = svg("g", {
        class: `element element-${element.kind}${element.shadow ? " element-shadow" : ""}`,
        opacity: element.opacity / 100,
        transform: `translate(${x} ${y}) rotate(${element.rotation} ${w / 2} ${height / 2})`,
      });
      // Without animations, an element that waits for one would sit there forever.
      if (!animate && element.animations.some((item) => item.timing === "event" && item.only_during_event)) group.style.display = "none";
      // Every animation moves a group of its own, so they add up instead of fighting.
      let inner = group;
      for (const animation of animate ? element.animations : []) {
        const layer = svg("g");
        layer.style.transformOrigin = `${w / 2}px ${height / 2}px`;
        inner.append(layer);
        inner = layer;
        this.#motions.push(new Motion(layer, element, animation, pulse));
      }
      this.#root.append(group);
      const update = drawers[element.kind](element, inner, zones);
      return { element, update };
    });
    clearInterval(this.#ticker);
    if (this.#updaters.some(({ update }) => update.moving)) {
      this.#ticker = setInterval(() => this.#update(true), animate ? 50 : 1000);
    }
    this.#host.replaceChildren(this.#root);
    for (const motion of this.#motions) motion.start();
  }

  #buildFrame() {
    clearInterval(this.#ticker);
    this.#updaters = [];
    this.#stopMotions();
    this.#frameReady = false;
    this.#frame = document.createElement("iframe");
    this.#frame.className = "widget-frame";
    this.#frame.title = "Widget";
    this.#frame.setAttribute("sandbox", "allow-scripts");
    this.#frame.src = "/frame";
    this.#host.replaceChildren(this.#frame);
  }

  #onMessage = (event) => {
    if (!this.#frame || event.source !== this.#frame.contentWindow) return;
    if (event.data?.type === "ready") {
      this.#frameReady = true;
      this.#post({ type: "load", code: this.#widget.code });
      this.#update();
    } else if (event.data?.type === "error") {
      this.#onCodeError?.(String(event.data.message));
    }
  };

  #post(message) {
    // The sandbox has no origin to name, and nothing in here is secret.
    if (this.#frameReady) this.#frame.contentWindow.postMessage(message, "*");
  }

  #update(movingOnly = false) {
    const widget = this.#widget;
    if (!widget) return;
    const values = this.#values;

    if (this.#frame) {
      this.#post(values ? { type: "reading", reading: values } : { type: "offline" });
      this.#frame.classList.toggle("is-hidden", !values && widget.hide_when_offline);
      return;
    }

    const now = Date.now();
    for (const { element, update } of this.#updaters) {
      if (movingOnly && !update.moving) continue;
      const max = element.max || widget.zones.max_hr;
      update({
        values,
        now,
        points: values ? this.#points : [],
        color: (element.zone_color && values?.zone_color) || element.color,
        fraction: values ? clamp((values.bpm - element.min) / Math.max(1, max - element.min), 0, 1) : 0,
      });
    }
    this.#root.classList.toggle("is-hidden", !values && widget.hide_when_offline);
    this.#root.classList.toggle("alert-low", values?.alert === "low");
    this.#root.classList.toggle("alert-high", values?.alert === "high");
    this.#root.classList.toggle("is-animated", widget.animate);
  }

  /** Each beat schedules the next one, so a changing rate never makes the heart skip. */
  #beat() {
    if (!this.#values) return;
    const period = 60_000 / this.#values.bpm;
    this.#beatTimer = setTimeout(() => this.#beat(), period);
    for (const motion of this.#motions) motion.beat();
  }
}
