/**
 * Draws a widget. Used by the page OBS loads and by the previews in the dashboard.
 * The OpenDeck plugin has Rust twins of the drawing code: keep them in step.
 */

import { clamp, drawers, endOf, zoneOf } from "./drawers.js";
import { Motion } from "./motion.js";
import { drawBackground, elementPaint, svg } from "./paint.js";

export { zoneOf };

const KEEP_MS = 300_000;

/** Shared by layouts and by the page: everything a placeholder can stand for. */
export function describe(reading, zones) {
  return {
    ...reading,
    zone_name: zones.names[reading.zone - 1],
    zone_color: zones.colors[reading.zone - 1],
    percent: Math.round((reading.bpm / zones.max_hr) * 100),
  };
}

/** Whether an element is supposed to be there. Rust twin: `Condition::holds`. */
export function holds({ kind, from, to, invert }, values) {
  if (kind === "always") return true;
  if (kind !== "measuring" && !values) return false;
  const within = (value) => value !== null && value !== undefined && value >= from && value <= to;
  const met = {
    zone: () => within(values.zone),
    bpm: () => within(values.bpm),
    percent: () => within(values.percent),
    measuring: () => Boolean(values),
    alert_low: () => values.alert === "low",
    alert_high: () => values.alert === "high",
    battery: () => within(values.battery),
    hrv: () => within(values.hrv),
  }[kind]();
  return met !== invert;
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
  #background;
  /** Which elements were visible, by their place in the list. */
  #seen = new Map();
  #onCodeError;
  #ghosts;
  #onMoment;

  /**
   * `ghosts` keeps elements faintly visible whose condition does not hold, for editing. `onMoment` hears
   * about everything a sound can follow.
   */
  constructor(host, { onCodeError, ghosts = false, onMoment } = {}) {
    this.#host = host;
    this.#onCodeError = onCodeError;
    this.#ghosts = ghosts;
    this.#onMoment = onMoment;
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
    const before = this.#values;
    this.#values = this.#widget ? describe(reading, this.#widget.zones) : reading;
    this.#update();
    this.#tell(before, this.#values);
    if (!this.#beatTimer) this.#beat();
  }

  #tell(before, after) {
    if (before && before.bpm !== after.bpm) this.#cue("change");
    if (before && before.zone !== after.zone) this.#cue("zone");
    if (!this.#onMoment) return;
    if (!before) this.#onMoment("start");
    else if (after.zone > before.zone) this.#onMoment("zone_up");
    else if (after.zone < before.zone) this.#onMoment("zone_down");
    if (after.alert && after.alert !== before?.alert) this.#onMoment(`alert_${after.alert}`);
  }

  /** Play the animations that wait for this event. */
  trigger(name) {
    this.#onMoment?.("event", name);
    this.#post({ type: "event", name });
    for (const motion of this.#motions) motion.trigger(name);
  }

  setGhosts(ghosts) {
    this.#ghosts = ghosts;
    this.#update();
  }

  /** Play the animations that wait for something to happen. */
  #cue(timing) {
    for (const motion of this.#motions) motion.cue(timing);
  }

  setIdle() {
    if (this.#values) this.#onMoment?.("stop");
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
    const background = drawBackground(layout, this.#root, animate);
    this.#background = background;
    this.#updaters = layout.elements.map((element, index) => this.#buildElement(element, index, zones, animate, pulse));
    clearInterval(this.#ticker);
    if (background?.moving || this.#updaters.some(({ update }) => update.moving)) {
      this.#ticker = setInterval(() => this.#update(true), animate ? 50 : 1000);
    }
    this.#host.replaceChildren(this.#root);
    for (const motion of this.#motions) motion.start();
  }

  #buildElement(element, index, zones, animate, pulse) {
    const { x, y, w, h: height } = element;
    const group = svg("g", {
      class: `element element-${element.kind}`,
      transform: `translate(${x} ${y}) rotate(${element.rotation} ${w / 2} ${height / 2})`,
    });
    if (element.shadow) {
      const strength = Math.round((element.shadow_opacity / 100) * 255).toString(16).padStart(2, "0");
      group.style.filter = `drop-shadow(${element.shadow_x}px ${element.shadow_y}px ${element.shadow_blur}px ${element.shadow_color}${strength})`;
    }
    // Without animations, an element that waits for one would sit there forever.
    if (!animate && element.animations.some((item) => item.timing === "event" && item.only_during_event)) group.style.display = "none";
    // Every animation moves a group of its own, so they add up instead of fighting.
    let inner = group;
    const motions = [];
    for (const animation of animate ? element.animations : []) {
      const layer = svg("g");
      layer.style.transformOrigin = `${w / 2}px ${height / 2}px`;
      inner.append(layer);
      inner = layer;
      motions.push(new Motion(layer, element, animation, pulse));
    }
    this.#motions.push(...motions);
    this.#root.append(group);
    const paint = elementPaint(element, inner);
    // Elements are rebuilt after every edit, which does not mean that they just arrived.
    const seen = this.#seen.get(index) ?? false;
    return { element, index, group, motions, paint, seen, update: drawers[element.kind](element, inner, zones) };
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
    const last = this.#points.at(-1);
    const state = {
      values,
      now,
      still: !widget.animate,
      points: values ? this.#points : [],
      beats: values && last && widget.animate ? last.beats + ((now - last.ts) * last.bpm) / 60_000 : 0,
    };
    if (!movingOnly || this.#background?.moving) this.#background?.update(state);
    for (const one of this.#updaters) {
      const { element, update } = one;
      if (!movingOnly) this.#showOrHide(one, values);
      if ((movingOnly && !update.moving) || (!one.seen && !this.#ghosts)) continue;
      const zone = element.zone_color && values?.zone_color;
      const color = zone || element.color;
      const end = endOf(element, widget.zones);
      const value = values?.[element.metric] ?? null;
      update({
        ...state,
        color,
        // What must stay readable on top of the colorful parts.
        plain: element.color,
        fill: one.paint(color, Boolean(zone)),
        fraction: value === null ? 0 : clamp((value - element.min) / Math.max(1, end - element.min), 0, 1),
      });
    }
    this.#root.classList.toggle("is-hidden", !values && widget.hide_when_offline);
    this.#root.classList.toggle("alert-low", values?.alert === "low");
    this.#root.classList.toggle("alert-high", values?.alert === "high");
    this.#root.classList.toggle("is-animated", widget.animate);
  }

  #showOrHide(one, values) {
    const visible = !one.element.hidden && holds(one.element.condition, values);
    one.group.classList.toggle("is-away", !visible && !this.#ghosts);
    one.group.style.opacity = (one.element.opacity / 100) * (visible ? 1 : this.#ghosts && !one.element.hidden ? 0.25 : 0);
    if (visible && !one.seen) for (const motion of one.motions) motion.cue("appear");
    one.seen = visible;
    this.#seen.set(one.index, visible);
  }

  /** Each beat schedules the next one, so a changing rate never makes the heart skip. */
  #beat() {
    if (!this.#values) return;
    const period = 60_000 / this.#values.bpm;
    this.#beatTimer = setTimeout(() => this.#beat(), period);
    for (const motion of this.#motions) motion.beat();
    this.#onMoment?.("beat");
  }
}
