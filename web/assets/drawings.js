import { t } from "./i18n.js";

/** Small drawings on ECG paper. All of them are decoration, so screen readers skip them. */

const SVG = "http://www.w3.org/2000/svg";
const HEART = "M27 57C11.500 44.500 3 34.500 3 23.500 3 14 9.700 7.500 17.500 7.500c4 0 7.300 1.900 9.500 5.200 2.200-3.300 5.500-5.200 9.500-5.200C44.300 7.500 51 14 51 23.500 51 34.500 42.500 44.500 27 57Z";
const BEAT = "h5c1.500 0 1.500-3 3-3s1.500 3 3 3h2l1.500 2 3-19 3.500 25 2.500-8h4c2 0 2-5 4.500-5s2.500 5 4.500 5h5";

let count = 0;

function s(tag, attributes = {}, ...children) {
  const element = document.createElementNS(SVG, tag);
  for (const [key, value] of Object.entries(attributes)) element.setAttribute(key, value);
  element.append(...children.filter((child) => child));
  return element;
}

const drawing = (name, width, height, ...children) =>
  s("svg", { class: `drawing ${name}`, viewBox: `0 0 ${width} ${height}`, "aria-hidden": "true" }, ...children);

/** The logo, with its pulse running off to the right. */
export function pulseBanner() {
  const inside = `drawing-${++count}`;
  const line = `M50 31H78${BEAT.repeat(60)}`;
  return s(
    "svg",
    { class: "drawing pulse-banner", viewBox: "0 0 64 64", preserveAspectRatio: "xMinYMid meet", "aria-hidden": "true" },
    s("clipPath", { id: inside }, s("path", { d: HEART })),
    s("path", { class: "pulse-line", d: line, pathLength: 1 }),
    s("path", { class: "pulse-heart", d: HEART }),
    s("path", { class: "pulse-cut", d: "M20 31l5-13 7.500 25 5.500-12H60", "clip-path": `url(#${inside})` }),
  );
}

const WIDTH = 320;
const HEIGHT = 88;

/** What each trigger waits for: the course of a heart rate, and the part of it that counts. */
function story(trigger, zones) {
  const from = (zone) => (zone === 1 ? 40 : Math.ceil((zones.max_hr * zones.limits[zone - 2]) / 100));
  const hill = (low, high) => [low, low + 2, low - 1, high - 4, high, high - 2, low + 1, low - 2];
  switch (trigger.type) {
    case "above":
      return { course: hill(trigger.bpm - 24, trigger.bpm + 18), limits: [trigger.bpm], hot: { low: trigger.bpm } };
    case "below":
      return { course: hill(trigger.bpm + 24, trigger.bpm - 14), limits: [trigger.bpm], hot: { high: trigger.bpm } };
    case "exactly":
      return { course: [trigger.bpm - 14, trigger.bpm - 9, trigger.bpm, trigger.bpm + 8, trigger.bpm + 12], limits: [trigger.bpm], dots: [0.5] };
    case "steady":
      return { course: [104, 88, 110, 92, 93, 92, 93, 92, 93], hot: { start: 0.42, end: 1 } };
    case "zone_up":
      return { course: [92, 94, 93, 118, 120, 119], limits: [106], names: [t("Zone")], hot: { low: 106 } };
    case "zone_down":
      return { course: [118, 120, 119, 94, 92, 93], limits: [106], names: [t("Zone")], hot: { high: 106 } };
    case "zone_time": {
      const low = from(trigger.from);
      return { course: [low - 14, low + 8, low + 10, low - 9, low - 7, low + 9, low + 12], limits: [low], hot: { low }, dots: [0.92] };
    }
    case "low":
      return { course: [92, 78, 90, 74, 88, 84, 62, 66], limits: [74], names: [t("Low")], hot: { high: 73 } };
    case "battery_below":
      return { course: [96, 88, 79, 70, 58, 44, 30], limits: [44], names: [`${trigger.percent} %`], hot: { high: 44 } };
    case "hrv_below":
      return { course: hill(trigger.ms + 20, Math.max(1, trigger.ms - 12)), limits: [trigger.ms], hot: { high: trigger.ms } };
    case "hrv_above":
      return { course: hill(Math.max(1, trigger.ms - 20), trigger.ms + 16), limits: [trigger.ms], hot: { low: trigger.ms } };
    case "connected":
      return { course: [88, 92, 89, 94, 90, 93], start: 0.35, dots: [0.35], hot: {} };
    case "disconnected":
      return { course: [90, 94, 89, 92, 90, 93], end: 0.65, dots: [0.65] };
    case "signal":
      return { course: [88, 92, 89, 94, 90, 93, 89], dots: [0.5] };
    case "between":
    case "zone": {
      const [low, high] = trigger.type === "between"
        ? [trigger.low, trigger.high]
        : [from(trigger.from), trigger.to === 5 ? zones.max_hr : from(trigger.to + 1)];
      const room = Math.max(8, (high - low) * 0.45);
      const middle = (low + high) / 2;
      return { course: [low - room, low - room * 0.8, middle, middle + 1, middle - 1, high + room * 0.6, high + room], limits: [low, high], hot: { low, high } };
    }
    case "rise":
      return { course: [90, 91, 89, 90, 90 + trigger.by, 91 + trigger.by, 89 + trigger.by], hot: { start: 0.49, end: 0.68 } };
    case "fall":
      return { course: [90 + trigger.by, 91 + trigger.by, 89 + trigger.by, 90 + trigger.by, 90, 91, 89], hot: { start: 0.49, end: 0.68 } };
    case "record":
      return { course: [80, 104, 84, 110, 86, 92, 128, 122], limits: [110], names: [t("High")], hot: { low: 111 } };
    case "measuring":
      return { course: [88, 92, 89, 94, 90, 93], start: 0.35, dots: [0.35], hot: {} };
    case "stopped":
      return { course: [90, 94, 89, 92, 90, 93], end: 0.65, dots: [0.65] };
    default:
      return { course: [88, 92, 89, 94, 90, 93, 89], dots: [0.2, 0.4, 0.6, 0.8] };
  }
}

/** Show when an automation runs. The red part of the line is where it happens. */
export function triggerDrawing(trigger, zones) {
  const { course, limits = [], names = limits, hot, start = 0, end = 1, dots = [] } = story(trigger, zones);
  const values = [...course, ...limits];
  const [lowest, highest] = [Math.min(...values), Math.max(...values)];
  const spread = Math.max(12, highest - lowest);
  const y = (bpm) => HEIGHT - 16 - ((bpm - (lowest + highest - spread) / 2) / spread) * (HEIGHT - 32);

  // Ease from one value to the next, with a little life in between.
  const at = (share) => {
    const position = share * (course.length - 1);
    const index = Math.min(course.length - 2, Math.floor(position));
    const part = position - index;
    const eased = part * part * (3 - 2 * part);
    return course[index] + (course[index + 1] - course[index]) * eased + Math.sin(share * 74) * spread * 0.018;
  };
  let line = "";
  for (let x = Math.round(start * WIDTH); x <= end * WIDTH; x += 2) line += `${line ? "L" : "M"}${x} ${y(at(x / WIDTH)).toFixed(1)}`;

  const id = `drawing-${++count}`;
  const top = hot?.high === undefined ? 0 : y(hot.high);
  const bottom = hot?.low === undefined ? HEIGHT : y(hot.low);
  const left = (hot?.start ?? 0) * WIDTH;
  const right = (hot?.end ?? 1) * WIDTH;
  const area = { x: left, y: top, width: Math.max(0, right - left), height: Math.max(0, bottom - top) };
  const shaded = hot && (limits.length > 0 || hot.start !== undefined);

  return drawing(
    "trigger-drawing", WIDTH, HEIGHT,
    s("clipPath", { id }, s("rect", hot ? area : { width: 0, height: 0 })),
    shaded && s("rect", { class: "drawing-area", ...area }),
    ...limits.map((limit) => s("path", { class: "drawing-limit", d: `M0 ${y(limit)}H${WIDTH}` })),
    s("path", { class: "drawing-line", d: line }),
    s("path", { class: "drawing-line drawing-hot", d: line, "clip-path": `url(#${id})` }),
    ...dots.map((share) => s("circle", { class: "drawing-dot", cx: share * WIDTH, cy: y(at(share)), r: 5 })),
    ...limits.map((limit, index) => {
      const label = s("text", { class: "drawing-label", x: 6, y: y(limit) - 4 });
      label.textContent = names[index];
      return label;
    }),
  );
}
