import { controls, more } from "./controls.js";
import { h } from "./dom.js";
import { KINDS } from "./elements.js";
import { t } from "./i18n.js";
import { motionFields } from "./motion-fields.js";
import { gradientFields } from "./paint-fields.js";
import { pictureFields } from "./pictures.js";

const PLACEHOLDERS = ["bpm", "min", "avg", "max", "zone", "zone_name", "percent", "hrv", "battery"];
const CHARTS = [["line", t("Line")], ["area", t("Filled area")], ["bars", t("Bars")], ["ecg", t("Heart monitor")]];
const METRICS = [["bpm", t("Heart rate")], ["min", t("Lowest")], ["avg", t("Average")], ["max", t("Highest")], ["hrv", t("Variability")], ["battery", t("Battery")]];
const SHAPES = [
  ["rectangle", t("Rectangle")], ["ellipse", t("Circle")], ["triangle", t("Triangle")], ["diamond", t("Diamond")], ["hexagon", t("Hexagon")],
  ["star", t("Star")], ["heart", t("Heart")], ["drop", t("Drop")], ["bolt", t("Lightning bolt")],
];
const CONDITIONS = [
  ["always", t("Always")],
  ["zone", t("In some effort zones")],
  ["bpm", t("In a range of heart rates")],
  ["percent", t("In a range of effort (% of maximum)")],
  ["measuring", t("While measuring")],
  ["alert_high", t("During the high alert")],
  ["alert_low", t("During the low alert")],
  ["battery", t("At some battery levels")],
  ["hrv", t("In a range of variability")],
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
    make.text(t("Text"), "text", { maxLength: 200, dataset: { main: "yes" } }),
    h("div", { class: "chips", role: "group", "aria-label": t("Insert a value") }, PLACEHOLDERS.map((name) =>
      h("button", { type: "button", onclick: () => {
        editor.begin();
        editor.write({ text: `${editor.read().text}{${name}}`.slice(0, 200) });
        editor.redraw();
      } }, `{${name}}`))),
    make.number(t("Size"), "size", { min: 4, max: 4000 }),
    make.slider(t("Weight"), "weight", { min: 100, max: 900, step: 10, unit: "" }),
    make.slider(t("Letter width"), "stretch", { min: 62, max: 125 }),
    make.number(t("Space between letters"), "spacing", { min: -100, max: 500 }),
    make.buttons(t("Alignment"), "align", [["left", t("Left")], ["center", t("Center")], ["right", t("Right")]]),
    make.text(t("Font"), "font", { maxLength: 64, pattern: "[\\p{L}\\p{N} _\\-]*", hint: t("Archivo is built in. Other fonts must be installed on the computer that runs OBS.") }),
    make.toggle(t("Digits roll"), "rolling", t("Like an old counter. Shows the first color of a gradient.")),
  ];

  const chart = () => [
    structural.choice(t("Style"), "chart", CHARTS, {
      hint: element.chart === "ecg" ? t("Drawn from your heart rate. It is not a real ECG.") : undefined,
      // A minute of heartbeats is a hedge, not a heart monitor.
      also: (style) => ({ seconds: style === "ecg" ? Math.min(element.seconds, 6) : element.chart === "ecg" ? 60 : element.seconds }),
    }),
    make.whole(t("Time span (seconds)"), "seconds", { min: 3, max: 300 }),
    make.number(t("Thickness"), "stroke", { min: 0, max: 500 }),
    make.toggle(t("Grid"), "grid"),
    element.chart !== "ecg" && [
      make.toggle(t("Numbers"), "labels"),
      make.number(t("Number size"), "size", { min: 4, max: 4000 }),
      structural.toggle(t("Fixed range"), "fixed_range", t("Otherwise the chart zooms in on your readings.")),
      element.fixed_range && range(),
    ],
  ];

  const range = () => [
    h("div", { class: "pair-fields" }, make.whole(t("Starts at"), "min", { min: 0, max: 500 }), make.whole(t("Ends at"), "max", { min: 0, max: 500 })),
    h("p", { class: "hint" }, t("An end of 0 stands for your maximum heart rate, or 100 for battery and variability.")),
  ];

  const gaugeFields = () => [
    make.choice(t("Shows"), "metric", METRICS),
    range(),
    (kind === "ring" || kind === "speedo") && [make.number(t("Thickness"), "stroke", { min: 0, max: 500 }), make.slider(t("Goes around"), "sweep", { min: 30, max: 360, unit: "°" })],
    kind === "speedo" && [make.toggle(t("Numbers"), "labels"), make.number(t("Number size"), "size", { min: 4, max: 4000 })],
    kind === "bar" && make.whole(t("Lamps"), "segments", { min: 0, max: 60, hint: t("0 makes one smooth bar.") }),
    make.slider(t("Visibility of the empty part"), "track"),
  ];

  const picture = () => pictureFields({
    label: kind === "heart" ? t("Your own heart picture") : t("Picture"),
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
    heart: () => [structural.toggle(t("Fills up with your heart rate"), "filling"), picture()],
    box: () => [
      structural.choice(t("Shape"), "shape", SHAPES),
      element.shape === "rectangle" && make.number(t("Corner radius"), "radius", { min: 0, max: 4000 }),
      structural.toggle(t("Fills up with your heart rate"), "filling"),
    ],
    image: () => [picture(), make.number(t("Corner radius"), "radius", { min: 0, max: 4000 })],
    ring: () => [],
    speedo: () => [],
    bar: () => [],
    zones: () => [make.number(t("Corner radius"), "radius", { min: 0, max: 4000 }), h("p", { class: "hint" }, t("Zone colors are set on the Settings page."))],
    ripple: () => [make.whole(t("Rings at once"), "count", { min: 1, max: 60 }), make.number(t("Thickness"), "stroke", { min: 0, max: 500 })],
    particles: () => [
      make.choice(t("Made of"), "shape", SHAPES),
      make.whole(t("How many"), "count", { min: 1, max: 60 }),
      make.number(t("Size"), "size", { min: 4, max: 4000 }),
      make.slider(t("Speed"), "speed", { min: 10, max: 500 }),
      make.slider(t("Direction"), "direction", { min: 0, max: 360, unit: "°", hint: t("0 is up, 90 is to the right. They keep time with your heart.") }),
    ],
  }[kind]();

  const zoneLabel = kind === "speedo" || (kind === "bar" && element.segments > 0) ? t("Show the colors of the effort zones") : t("Use the color of the effort zone");
  const paints = kind !== "zones" && kind !== "image" && !element.url;
  const look = [
    paints && gradientFields({
      gradient: element.gradient,
      begin: editor.begin,
      onChange: (gradient) => editor.write({ gradient }),
      plain: () => make.color(t("Color"), "color"),
    }),
    paints && make.toggle(zoneLabel, "zone_color"),
    kind === "bar" && make.number(t("Corner radius"), "radius", { min: 0, max: 4000 }),
    make.slider(t("Opacity"), "opacity"),
    structural.toggle(t("Shadow"), "shadow"),
    element.shadow && more(t("Shadow or glow"), "shadow",
      make.color(t("Shadow color"), "shadow_color"),
      make.slider(t("Strength"), "shadow_opacity"),
      make.number(t("Softness"), "shadow_blur", { min: 0, max: 200 }),
      h("div", { class: "pair-fields" }, make.number(t("To the right"), "shadow_x", { min: -500, max: 500 }), make.number(t("Down"), "shadow_y", { min: -500, max: 500 })),
      h("p", { class: "hint" }, t("A bright color without an offset makes it glow."))),
    ["text", "heart", "box"].includes(kind) && !element.url && more(t("Outline"), "outline", make.number(t("Thickness"), "outline", { min: 0, max: 200 }), make.color(t("Outline color"), "outline_color")),
  ];

  return [
    h("h2", {}, KINDS[kind]),
    make.text(t("Name"), "name", { maxLength: 64, placeholder: t("Optional") }),
    h("div", { class: "place-fields" }, make.number("X", "x", { min: -8000, max: 8000 }), make.number("Y", "y", { min: -8000, max: 8000 }), make.number(t("Turned °"), "rotation", { min: -360, max: 360 }), make.number(t("Width"), "w", { min: 1, max: 8000 }), make.number(t("Height"), "h", { min: 1, max: 8000 })),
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
    structural.choice(t("Show it"), "kind", CONDITIONS, { also: (picked) => (RANGES[picked] ? { from: RANGES[picked][0], to: RANGES[picked][1] } : {}) }),
    RANGES[kind] && h("div", { class: "pair-fields" }, make.whole(t("From"), "from", { min, max }), make.whole(t("To"), "to", { min, max })),
    kind !== "always" && make.toggle(t("The other way around"), "invert", t("Shows it whenever this is not the case.")),
  ];
}
