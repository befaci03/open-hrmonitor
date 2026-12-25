import { t } from "./i18n.js";
/** What can be put on a canvas, and how to handle it there. */
import { ANIMATION } from "./motion.js";

export const KINDS = {
  text: t("Text"),
  heart: t("Heart"),
  trace: t("Chart"),
  ring: t("Ring gauge"),
  speedo: t("Speedometer"),
  bar: t("Bar gauge"),
  zones: t("Zone segments"),
  box: t("Shape"),
  image: t("Picture"),
  ripple: t("Ripples"),
  particles: t("Particles"),
};

export const GRADIENT = { kind: "none", colors: ["#ff5a6e", "#8a2be2"], angle: 90 };

export const BASE = {
  kind: "text", name: "", hidden: false, locked: false, condition: { kind: "always", from: 4, to: 5, invert: false },
  x: 0, y: 0, w: 100, h: 100, rotation: 0, opacity: 100, color: "#ffffff", zone_color: false, gradient: GRADIENT,
  shadow: false, shadow_color: "#000000", shadow_opacity: 60, shadow_blur: 4, shadow_x: 0, shadow_y: 2,
  outline: 0, outline_color: "#000000", animations: [], text: "", font: "Archivo", size: 32, weight: 600, stretch: 100,
  align: "center", spacing: 0, rolling: false, shape: "rectangle", filling: false, metric: "bpm", segments: 0, sweep: 270,
  track: 22, count: 12, speed: 100, direction: 0, stroke: 6, radius: 0, chart: "line", seconds: 60, grid: false,
  labels: false, fixed_range: false, min: 40, max: 0, url: "",
};

const RED = "#e8344e";
const NUMBER = { text: "{bpm}", w: 180, h: 110, size: 120, weight: 800, stretch: 75, shadow: true };

/** What the Add menu offers, in groups. Sizes are for a canvas about 420 pixels wide. */
export const ADDABLE = [
  [t("Words"), [
    [t("Heart rate"), NUMBER],
    [t("Rolling digits"), { ...NUMBER, rolling: true }],
    [t("Text"), { text: "BPM", w: 120, h: 40, size: 32, shadow: true }],
    [t("Zone name"), { text: "{zone_name}", w: 200, h: 44, size: 34, weight: 700, zone_color: true, shadow: true }],
  ]],
  [t("Hearts"), [
    [t("Beating heart"), { kind: "heart", w: 90, h: 86, color: RED, animations: [ANIMATION], shadow: true }],
    [t("Heart that fills up"), { kind: "heart", w: 130, h: 124, color: RED, filling: true, animations: [ANIMATION], shadow: true }],
    [t("Ripples"), { kind: "ripple", w: 150, h: 150, color: RED, stroke: 6, count: 3 }],
    [t("Floating hearts"), { kind: "particles", w: 220, h: 150, color: RED, shape: "heart", size: 24 }],
  ]],
  [t("Charts"), [
    [t("Chart"), { kind: "trace", w: 280, h: 110, color: RED, stroke: 4, chart: "area", grid: true, labels: true, size: 14 }],
    [t("Heart monitor line"), { kind: "trace", w: 280, h: 90, color: "#2fd27a", stroke: 3, chart: "ecg", seconds: 5 }],
  ]],
  [t("Gauges"), [
    [t("Ring"), { kind: "ring", w: 140, h: 140, color: RED, stroke: 14 }],
    [t("Speedometer"), { kind: "speedo", w: 160, h: 160, zone_color: true, stroke: 14, sweep: 240, labels: true, size: 11 }],
    [t("Bar"), { kind: "bar", w: 260, h: 16, color: RED, radius: 8 }],
    [t("Row of lamps"), { kind: "bar", w: 280, h: 20, color: RED, radius: 3, segments: 20, zone_color: true }],
    [t("Zone segments"), { kind: "zones", w: 260, h: 14, radius: 7 }],
    [t("Battery"), { kind: "bar", w: 60, h: 18, color: "#2fd27a", radius: 4, metric: "battery", min: 0, max: 100 }],
  ]],
  [t("Other"), [
    [t("Shape"), { kind: "box", w: 200, h: 100, color: "#1d1722", opacity: 70, radius: 16 }],
    [t("Picture"), { kind: "image", w: 120, h: 120 }],
  ]],
];

/** These would look squashed if only one of their sides grew. */
const KEEPS_SHAPE = ["heart", "ring", "speedo", "ripple", "image"];
const LENGTHS = ["size", "stroke", "radius", "outline", "spacing", "shadow_blur", "shadow_x", "shadow_y"];

export const round = (value) => Math.round(value * 10) / 10;

export const nameOf = (element) => element.name || (element.kind === "text" ? element.text || t("Empty text") : KINDS[element.kind]);

export function rotate(x, y, degrees) {
  const angle = (degrees * Math.PI) / 180;
  return [x * Math.cos(angle) - y * Math.sin(angle), x * Math.sin(angle) + y * Math.cos(angle)];
}

/** Make everything about an element larger or smaller, without moving its corner. */
function sized(element, factor) {
  const next = { ...element };
  for (const key of LENGTHS) next[key] = round(element[key] * factor);
  next.size = Math.max(4, next.size);
  return next;
}

/** Move and scale an element along with its surroundings, seen from the point `from`. */
export function stretch(element, sx, sy, [fx, fy] = [0, 0]) {
  const s = Math.min(sx, sy);
  const [kx, ky] = KEEPS_SHAPE.includes(element.kind) ? [s, s] : [sx, sy];
  const [w, h] = [Math.max(1, element.w * kx), Math.max(1, element.h * ky)];
  return {
    ...sized(element, s),
    w: round(w),
    h: round(h),
    x: round(fx + (element.x + element.w / 2 - fx) * sx - w / 2),
    y: round(fy + (element.y + element.h / 2 - fy) * sy - h / 2),
  };
}

/** The upright box around an element, as [left, top, right, bottom]. */
export function boundsOf({ x, y, w, h, rotation }) {
  const corners = [[-w, -h], [w, -h], [w, h], [-w, h]].map(([cx, cy]) => rotate(cx / 2, cy / 2, rotation));
  const [xs, ys] = [0, 1].map((axis) => corners.map((corner) => corner[axis]));
  return [x + w / 2 + Math.min(...xs), y + h / 2 + Math.min(...ys), x + w / 2 + Math.max(...xs), y + h / 2 + Math.max(...ys)];
}

export function boundsOfAll(elements) {
  const all = elements.map(boundsOf);
  return [0, 1, 2, 3].map((side) => (side < 2 ? Math.min : Math.max)(...all.map((box) => box[side])));
}
