/**
 * Works out what a widget looks like, for previews. The dashboard asks its server, whose Rust twin is
 * crates/protocol/src/widget.rs. test/looks.json holds examples that both have to agree on.
 *
 * Widgets come from strangers and nobody has checked their values here, so whatever does not fit is
 * replaced by the default.
 */

export const ZONES = {
  max_hr: 190,
  limits: [60, 70, 80, 90],
  colors: ["#5b8def", "#2fae8f", "#e0a526", "#ec7430", "#e0344b"],
  names: ["Warm-up", "Light", "Moderate", "Hard", "Maximum"],
};
const KINDS = ["text", "heart", "trace", "ring", "bar", "zones", "box", "image", "speedo", "ripple", "particles"];

const GRADIENT = { kind: "none", colors: ["#ff5a6e", "#8a2be2"], angle: 90 };
const BACKGROUND = {
  kind: "none", colors: ["#1d1722", "#5b2140"], angle: 135, turn_s: 0, zone_color: false, opacity: 100, radius: 16,
  border: 0, border_color: "#ffffff", url: "",
};
const FRAME = {
  at: 0, scale: 100, x: 0, y: 0, rotate: 0, skew: 0, opacity: 100, scale_x: 100, scale_y: 100, blur: 0, hue: 0, brightness: 100,
};
const ANIMATION = {
  effect: "beat", timing: "heart", duration_ms: 1000, beats: 1, delay_ms: 0, easing: "auto", reverse: false,
  only_from: 0, only_to: 0, strength: 100, intensify: false, stages: [], event: "", repeat: 1,
  only_during_event: false, frames: [], linear: false,
};
const ELEMENT = {
  kind: "text", name: "", hidden: false, locked: false, condition: { kind: "always", from: 4, to: 5, invert: false },
  x: 0, y: 0, w: 100, h: 100, rotation: 0, opacity: 100, color: "#ffffff", zone_color: false, gradient: GRADIENT,
  shadow: false, shadow_color: "#000000", shadow_opacity: 60, shadow_blur: 4, shadow_x: 0, shadow_y: 2,
  outline: 0, outline_color: "#000000", animations: [], text: "", font: "Archivo", size: 32, weight: 600, stretch: 100,
  align: "center", spacing: 0, rolling: false, shape: "rectangle", filling: false, metric: "bpm", segments: 0, sweep: 270,
  track: 22, count: 12, speed: 100, direction: 0, stroke: 6, radius: 0, chart: "line", seconds: 60, grid: false,
  labels: false, fixed_range: false, min: 40, max: 0, url: "",
};
const PRESET = {
  style: "pulse", text_color: "#ffffff", accent_color: "#e8344e", gradient: GRADIENT, background: BACKGROUND,
  font: "Archivo", stretch: 75, weight: 800, outline: 0, outline_color: "#000000", zone_colors: false, shadow: true,
  label: "BPM", width: 0, height: 0, heart_image: "", heart_animations: [ANIMATION],
};
const CONFIG = { animate: true, hide_when_offline: true, stale_after_s: 15, delay_ms: 0 };

const isColor = (text) => /^#[0-9a-f]{6}$/i.test(text);
const LISTS = {
  colors: (list, fallback) => {
    const colors = list.filter(isColor).slice(0, 6);
    return colors.length ? colors : fallback;
  },
  animations: (list) => list.slice(0, 4).map((one) => filled(ANIMATION, one)),
  frames: (list) => list.slice(0, 20).map((one) => filled(FRAME, one)),
  stages: (list) => list.slice(0, 10).map((one) => filled({ from: 0, duration_ms: 1000 }, one)),
};
LISTS.heart_animations = LISTS.animations;
/** Numbers that could keep the browser busy forever. */
const MOST = { count: 60, segments: 60, seconds: 300 };

function fitting(key, fallback, value) {
  if (Array.isArray(fallback)) return structuredClone(Array.isArray(value) ? LISTS[key](value, fallback) : fallback);
  if (typeof fallback === "object") return filled(fallback, value);
  if (typeof value !== typeof fallback) return fallback;
  if (typeof value === "number") return Math.min(MOST[key] ?? 100_000, Math.max(-100_000, value));
  if (typeof value === "string" && isColor(fallback)) return isColor(value) ? value : fallback;
  if (key === "font") return /^[\p{L}\p{N} _-]{0,64}$/u.test(value) ? value : fallback;
  return typeof value === "string" ? value.slice(0, 200) : value;
}

/** Everything in `defaults`, with the values of `given` where they fit. */
function filled(defaults, given) {
  return Object.fromEntries(Object.entries(defaults).map(([key, fallback]) => [key, fitting(key, fallback, given?.[key])]));
}

const side = (length) => Math.min(3840, Math.max(16, Math.round(length)));

function presetOf(given) {
  const preset = filled(PRESET, given);
  // From before there was `background`.
  const { background_color: color, background_opacity: opacity } = given ?? {};
  if (opacity > 0 && opacity <= 100 && preset.background.kind === "none") {
    Object.assign(preset.background, { kind: "solid", opacity });
    preset.background.colors[0] = isColor(color) ? color : "#1d1722";
  }
  return preset;
}

/** Spell a preset out as elements. */
function presetLayout(preset) {
  const place = (kind, x, y, w, h, more) => ({ ...structuredClone(ELEMENT), kind, x, y, w, h, ...more });
  const accent = { color: preset.accent_color, zone_color: preset.zone_colors, gradient: preset.gradient, shadow: preset.shadow };
  const text = (words, size, x, y, w, h, more) => place("text", x, y, w, h, {
    text: words, size, color: preset.text_color, shadow: preset.shadow, align: "left", font: preset.font,
    outline: (size * preset.outline) / 100, outline_color: preset.outline_color, ...more,
  });
  const number = (size, x, y, w, h, more) => text("{bpm}", size, x, y, w, h, { weight: preset.weight, stretch: preset.stretch, ...more });
  const label = (size, x, y, w, h, more) => text(preset.label, size, x, y, w, h, more);
  const bright = (kind, x, y, w, h, more) => place(kind, x, y, w, h, { ...accent, ...more });
  const heart = (x, y, w, h, more) => bright("heart", x, y, w, h, { url: preset.heart_image, animations: preset.heart_animations, ...more });
  const center = { align: "center" };

  const styles = {
    pulse: () => [420, 160, heart(24, 30, 104, 100), number(130, 142, 16, 190, 128), label(30, 336, 92, 80, 36)],
    minimal: () => [240, 180, number(140, 10, 12, 220, 116, center), label(28, 10, 134, 220, 34, center)],
    trace: () => [600, 180, number(116, 24, 20, 170, 104), label(26, 26, 128, 170, 32), bright("trace", 206, 26, 370, 128, { stroke: 5 })],
    ring: () => [300, 300, bright("ring", 20, 20, 260, 260, { stroke: 20 }), number(110, 50, 84, 200, 100, center), label(26, 60, 188, 180, 32, center)],
    zones: () => [
      480, 170, number(112, 24, 14, 170, 100), label(26, 200, 34, 250, 32),
      text("{zone_name}", 32, 200, 70, 256, 38, { ...accent, weight: 700 }),
      place("zones", 24, 130, 432, 14, { radius: 7, shadow: preset.shadow }),
    ],
    stats: () => [
      520, 170, heart(22, 46, 72, 68), number(120, 108, 20, 170, 108), label(22, 110, 126, 170, 28),
      ...[["Low", "{min}"], ["Average", "{avg}"], ["High", "{max}"]].flatMap(([name, value], row) => [
        text(name, 24, 320, 24 + row * 42, 110, 34, { opacity: 75 }),
        text(value, 30, 420, 24 + row * 42, 74, 34, { align: "right", weight: 700 }),
      ]),
    ],
    speedo: () => [
      320, 290, bright("speedo", 20, 6, 280, 280, { labels: true, stroke: 18, sweep: 240, size: 17 }),
      number(76, 90, 182, 140, 66, center), label(20, 90, 250, 140, 26, center),
    ],
    filling: () => [280, 270, heart(20, 12, 240, 230, { filling: true }), number(92, 50, 68, 180, 82, center), label(24, 70, 148, 140, 30, center)],
    counter: () => [330, 160, number(140, 20, 14, 210, 132, { rolling: true }), label(30, 236, 96, 90, 36)],
    monitor: () => [
      620, 200, bright("trace", 16, 16, 410, 168, { chart: "ecg", seconds: 5, stroke: 4, grid: true }),
      number(116, 436, 34, 170, 100, center), label(26, 436, 138, 170, 32, center),
    ],
    ripple: () => [300, 300, bright("ripple", 6, 6, 288, 288, { stroke: 8, count: 3 }), number(104, 60, 92, 180, 92, center), label(24, 70, 186, 160, 30, center)],
    lamps: () => [440, 150, number(100, 22, 12, 170, 88), label(26, 190, 58, 220, 34), bright("bar", 22, 106, 396, 26, { segments: 20, radius: 3 })],
    hearts: () => [
      300, 260, bright("particles", 10, 6, 280, 248, { shape: "heart", size: 30, count: 14 }),
      number(128, 30, 66, 240, 112, center), label(28, 60, 180, 180, 34, center),
    ],
    card: () => [
      400, 200, heart(212, 14, 180, 172, { opacity: 22, shadow: false }), label(26, 28, 22, 220, 34), number(120, 26, 60, 200, 106),
      text("{zone_name}", 24, 220, 148, 152, 32, { opacity: 85, align: "right" }),
    ],
  };
  const [width, height, ...elements] = (Object.hasOwn(styles, preset.style) ? styles[preset.style] : styles.pulse)();
  const layout = { width, height, background: preset.background, elements: elements.filter(({ kind, text }) => kind !== "text" || text) };
  return resized(layout, preset.width, preset.height);
}

/** Fit everything onto a canvas of another size. Zero means: whatever keeps the proportions. */
function resized(layout, width, height) {
  if (width <= 0 && height <= 0) return layout;
  const [newWidth, newHeight] = [
    side(width > 0 ? width : (layout.width * height) / layout.height),
    side(height > 0 ? height : (layout.height * width) / layout.width),
  ];
  const scale = Math.min(newWidth / layout.width, newHeight / layout.height);
  const [left, top] = [(newWidth - layout.width * scale) / 2, (newHeight - layout.height * scale) / 2];
  for (const element of layout.elements) {
    element.x = left + element.x * scale;
    element.y = top + element.y * scale;
    for (const key of ["w", "h", "size", "stroke", "radius", "spacing", "outline", "shadow_blur", "shadow_x", "shadow_y"]) element[key] *= scale;
    element.w = Math.max(1, element.w);
    element.h = Math.max(1, element.h);
    element.size = Math.max(4, element.size);
  }
  return { ...layout, width: newWidth, height: newHeight };
}

function customLayout(given) {
  // What the editor starts with.
  if (!given || typeof given !== "object") return presetLayout(presetOf());
  const elements = (Array.isArray(given.elements) ? given.elements : []).slice(0, 50).map((one) => filled(ELEMENT, one));
  const { width, height } = filled({ width: 420, height: 160 }, given);
  return { width: side(width), height: side(height), background: filled(BACKGROUND, given.background), elements: elements.filter(({ kind }) => KINDS.includes(kind)) };
}

/** The config of a widget, ready to be drawn. Never contains code: that is only ever shown as text here. */
export function resolve(config) {
  const layout = config.mode === "custom" ? customLayout(config.layout) : presetLayout(presetOf(config.preset));
  return { ...filled(CONFIG, config), layout, code: null, zones: ZONES, sounds: [] };
}
