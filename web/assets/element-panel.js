import { controls, more } from "./controls.js";
import { h } from "./dom.js";
import { KINDS } from "./elements.js";
import { motionFields } from "./motion-fields.js";
import { gradientFields } from "./paint-fields.js";
import { pictureFields } from "./pictures.js";

const PLACEHOLDERS = ["bpm", "min", "avg", "max", "zone", "zone_name", "percent", "hrv", "battery"];
const CHARTS = [["line", "Line"], ["area", "Filled area"], ["bars", "Bars"], ["ecg", "Heart monitor"]];
const METRICS = [["bpm", "Heart rate"], ["min", "Lowest"], ["avg", "Average"], ["max", "Highest"], ["hrv", "Variability"], ["battery", "Battery"]];
const SHAPES = [
  ["rectangle", "Rectangle"], ["ellipse", "Circle"], ["triangle", "Triangle"], ["diamond", "Diamond"], ["hexagon", "Hexagon"],
  ["star", "Star"], ["heart", "Heart"], ["drop", "Drop"], ["bolt", "Lightning bolt"],
];
const CONDITIONS = [
  ["always", "Always"],
  ["zone", "In some effort zones"],
  ["bpm", "In a range of heart rates"],
  ["percent", "In a range of effort (% of maximum)"],
  ["measuring", "While measuring"],
  ["alert_high", "During the high alert"],
  ["alert_low", "During the low alert"],
  ["battery", "At some battery levels"],
  ["hrv", "In a range of variability"],
];
/** Sensible ranges to start from, with their limits. */
const RANGES = { zone: [4, 5, 1, 5], bpm: [140, 250, 25, 250], percent: [80, 100, 0, 200], battery: [0, 20, 0, 100], hrv: [0, 30, 0, 500] };

/**
 * All settings of one element. `editor` offers `read`, `write`, `begin`, `done` for simple changes,
 * `redraw` for the ones that need other fields, and `onTry` for events.
 */
export function elementPanel(editor) {
  const element = editor.read();
  const { kind } = element;
  const make = controls(editor);
  const structural = controls({ ...editor, done: editor.redraw });
  const gauge = ["ring", "speedo", "bar"].includes(kind) || element.filling;

  const text = () => [
    make.text("Text", "text", { maxLength: 200, dataset: { main: "yes" } }),
    h("div", { class: "chips", role: "group", "aria-label": "Insert a value" }, PLACEHOLDERS.map((name) =>
      h("button", { type: "button", onclick: () => {
        editor.begin();
        editor.write({ text: `${editor.read().text}{${name}}`.slice(0, 200) });
        editor.redraw();
      } }, `{${name}}`))),
    make.number("Size", "size", { min: 4, max: 4000 }),
    make.slider("Weight", "weight", { min: 100, max: 900, step: 10, unit: "" }),
    make.slider("Letter width", "stretch", { min: 62, max: 125 }),
    make.number("Space between letters", "spacing", { min: -100, max: 500 }),
    make.buttons("Alignment", "align", [["left", "Left"], ["center", "Center"], ["right", "Right"]]),
    make.text("Font", "font", { maxLength: 64, pattern: "[\\p{L}\\p{N} _\\-]*", hint: "Archivo is built in. Other fonts must be installed on the computer that runs OBS." }),
    make.toggle("Digits roll", "rolling", "Like an old counter. Shows the first color of a gradient."),
  ];

  const chart = () => [
    structural.choice("Style", "chart", CHARTS, {
      hint: element.chart === "ecg" ? "Drawn from your heart rate. It is not a real ECG." : undefined,
      // A minute of heartbeats is a hedge, not a heart monitor.
      also: (style) => ({ seconds: style === "ecg" ? Math.min(element.seconds, 6) : element.chart === "ecg" ? 60 : element.seconds }),
    }),
    make.whole("Time span (seconds)", "seconds", { min: 3, max: 300 }),
    make.number("Thickness", "stroke", { min: 0, max: 500 }),
    make.toggle("Grid", "grid"),
    element.chart !== "ecg" && [
      make.toggle("Numbers", "labels"),
      make.number("Number size", "size", { min: 4, max: 4000 }),
      structural.toggle("Fixed range", "fixed_range", "Otherwise the chart zooms in on your readings."),
      element.fixed_range && range(),
    ],
  ];

  const range = () => [
    h("div", { class: "pair-fields" }, make.whole("Starts at", "min", { min: 0, max: 500 }), make.whole("Ends at", "max", { min: 0, max: 500 })),
    h("p", { class: "hint" }, "An end of 0 stands for your maximum heart rate, or 100 for battery and variability."),
  ];

  const gaugeFields = () => [
    make.choice("Shows", "metric", METRICS),
    range(),
    (kind === "ring" || kind === "speedo") && [make.number("Thickness", "stroke", { min: 0, max: 500 }), make.slider("Goes around", "sweep", { min: 30, max: 360, unit: "°" })],
    kind === "speedo" && [make.toggle("Numbers", "labels"), make.number("Number size", "size", { min: 4, max: 4000 })],
    kind === "bar" && make.whole("Lamps", "segments", { min: 0, max: 60, hint: "0 makes one smooth bar." }),
    make.slider("Visibility of the empty part", "track"),
  ];

  const picture = () => pictureFields({
    label: kind === "heart" ? "Your own heart picture" : "Picture",
    url: element.url,
    onPick: (url) => {
      // The selection may have moved on while the file was on its way.
      if (!editor.isCurrent()) return;
      editor.begin();
      editor.write({ url });
      if (kind === "heart") editor.redraw();
    },
  });

  const content = {
    text,
    trace: chart,
    heart: () => [structural.toggle("Fills up with your heart rate", "filling"), picture()],
    box: () => [
      structural.choice("Shape", "shape", SHAPES),
      element.shape === "rectangle" && make.number("Corner radius", "radius", { min: 0, max: 4000 }),
      structural.toggle("Fills up with your heart rate", "filling"),
    ],
    image: () => [picture(), make.number("Corner radius", "radius", { min: 0, max: 4000 })],
    ring: () => [],
    speedo: () => [],
    bar: () => [],
    zones: () => [make.number("Corner radius", "radius", { min: 0, max: 4000 }), h("p", { class: "hint" }, "Zone colors are set on the Settings page.")],
    ripple: () => [make.whole("Rings at once", "count", { min: 1, max: 60 }), make.number("Thickness", "stroke", { min: 0, max: 500 })],
    particles: () => [
      make.choice("Made of", "shape", SHAPES),
      make.whole("How many", "count", { min: 1, max: 60 }),
      make.number("Size", "size", { min: 4, max: 4000 }),
      make.slider("Speed", "speed", { min: 10, max: 500 }),
      make.slider("Direction", "direction", { min: 0, max: 360, unit: "°", hint: "0 is up, 90 is to the right. They keep time with your heart." }),
    ],
  }[kind]();

  const zoneLabel = kind === "speedo" || (kind === "bar" && element.segments > 0) ? "Show the colors of the effort zones" : "Use the color of the effort zone";
  const paints = kind !== "zones" && kind !== "image" && !element.url;
  const look = [
    paints && gradientFields({
      gradient: element.gradient,
      begin: editor.begin,
      onChange: (gradient) => editor.write({ gradient }),
      plain: () => make.color("Color", "color"),
    }),
    paints && make.toggle(zoneLabel, "zone_color"),
    kind === "bar" && make.number("Corner radius", "radius", { min: 0, max: 4000 }),
    make.slider("Opacity", "opacity"),
    structural.toggle("Shadow", "shadow"),
    element.shadow && more("Shadow or glow", "shadow",
      make.color("Shadow color", "shadow_color"),
      make.slider("Strength", "shadow_opacity"),
      make.number("Softness", "shadow_blur", { min: 0, max: 200 }),
      h("div", { class: "pair-fields" }, make.number("To the right", "shadow_x", { min: -500, max: 500 }), make.number("Down", "shadow_y", { min: -500, max: 500 })),
      h("p", { class: "hint" }, "A bright color without an offset makes it glow.")),
    ["text", "heart", "box"].includes(kind) && !element.url && more("Outline", "outline", make.number("Thickness", "outline", { min: 0, max: 200 }), make.color("Outline color", "outline_color")),
  ];

  return [
    h("h2", {}, KINDS[kind]),
    make.text("Name", "name", { maxLength: 64, placeholder: "Optional" }),
    h("div", { class: "place-fields" }, make.number("X", "x", { min: -8000, max: 8000 }), make.number("Y", "y", { min: -8000, max: 8000 }), make.number("Turned °", "rotation", { min: -360, max: 360 }), make.number("Width", "w", { min: 1, max: 8000 }), make.number("Height", "h", { min: 1, max: 8000 })),
    content,
    gauge && gaugeFields(),
    look,
    conditionFields(editor),
    motionFields({
      animations: element.animations,
      begin: editor.begin,
      onChange: (animations) => editor.write({ animations }),
      onTry: editor.onTry,
    }),
  ].flat(Infinity).filter(Boolean);
}

function conditionFields(editor) {
  const read = () => editor.read().condition;
  const write = (changes) => editor.write({ condition: { ...read(), ...changes } });
  const make = controls({ ...editor, read, write });
  const structural = controls({ ...editor, read, write, done: editor.redraw });
  const { kind } = read();
  const [, , min, max] = RANGES[kind] ?? [];
  return [
    structural.choice("Show it", "kind", CONDITIONS, { also: (picked) => (RANGES[picked] ? { from: RANGES[picked][0], to: RANGES[picked][1] } : {}) }),
    RANGES[kind] && h("div", { class: "pair-fields" }, make.whole("From", "from", { min, max }), make.whole("To", "to", { min, max })),
    kind !== "always" && make.toggle("The other way around", "invert", "Shows it whenever this is not the case."),
  ];
}
