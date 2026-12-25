import { controls, redrawable } from "./controls.js";
import { field, h } from "./dom.js";
import { t } from "./i18n.js";
import { pictureFields } from "./pictures.js";

const MAX_COLORS = 6;
/** Starting points, so that nobody has to stare at two empty color pickers. */
const BLENDS = [
  [t("Sunset"), ["#ff512f", "#f09819"]],
  [t("Berry"), ["#8e2de2", "#ff2f7e"]],
  [t("Ocean"), ["#0f2027", "#2c7da0", "#61e3e8"]],
  [t("Forest"), ["#0b3d2e", "#38b36b"]],
  [t("Night"), ["#141e30", "#3b4a7a"]],
  [t("Candy"), ["#ff9a9e", "#fad0c4", "#a18cd1"]],
  [t("Fire"), ["#3a0000", "#d31027", "#ffb347"]],
  [t("Aurora"), ["#00c9a7", "#845ec2", "#ff6f91"]],
  [t("Gold"), ["#8a5a12", "#f5d376", "#b47d1c"]],
  [t("Steel"), ["#30343f", "#8d99ae"]],
  [t("Rainbow"), ["#ff3b3b", "#ffb03b", "#3bff7a", "#3ba7ff", "#a53bff"]],
];

const css = (colors) => `linear-gradient(90deg, ${colors.join(", ")})`;

/** A list of colors with buttons to add and remove some. */
function colorList({ colors, make, onChange, first }) {
  return h(
    "div",
    { class: "field" },
    h("span", { class: "label" }, t("Colors")),
    h("div", { class: "color-list" }, colors.map((color, index) => {
      const input = make.live(h("input", { type: "color", list: "palette", value: color, "aria-label": index || !first ? t`Color ${index + 1}` : first }), (field) => field.value, (value) => onChange((now) => now.map((old, at) => (at === index ? value : old)), false));
      return h("span", { class: "color-stop" }, input, colors.length > 1 && h("button", { type: "button", "aria-label": t`Remove color ${index + 1}`, onclick: () => onChange((now) => now.filter((_, at) => at !== index), true) }, "✕"));
    }), colors.length < MAX_COLORS && h("button", { type: "button", class: "button button-small", onclick: () => onChange((now) => [...now, now.at(-1)], true) }, t("Add"))),
  );
}

function blendPicker(onPick) {
  return h("div", { class: "blends", role: "group", "aria-label": t("Ready-made blends") }, BLENDS.map(([name, colors]) => {
    const swatch = h("button", { type: "button", title: name, "aria-label": name, onclick: () => onPick(colors) });
    swatch.style.background = css(colors);
    return swatch;
  }));
}

/** What lies behind a widget: nothing, a color, a gradient or a picture. */
export function backgroundFields({ background, begin, onChange }) {
  let now = background;
  const write = (changes) => {
    now = { ...now, ...changes };
    onChange(now);
  };
  const root = redrawable("field-group", () => {
    const make = controls({ read: () => now, write, begin });
    const structural = controls({ read: () => now, write, begin, done: () => root.redraw() });
    const { kind } = now;
    const blended = ["linear", "radial", "conic"].includes(kind);
    const setColors = (change, redraw) => {
      if (redraw) begin?.();
      write({ colors: change(now.colors) });
      if (redraw) root.redraw();
    };
    return [
      structural.choice(t("Background"), "kind", [["none", t("See-through")], ["solid", t("One color")], ["linear", t("Gradient")], ["radial", t("Gradient from the center")], ["conic", t("Color wheel")], ["picture", t("Picture")]], {
        also: (picked) => (["linear", "radial", "conic"].includes(picked) && now.colors.length < 2 ? { colors: [now.colors[0], "#ff5a6e"] } : {}),
      }),
      kind === "solid" && field(t("Color"), make.live(h("input", { type: "color", list: "palette", value: now.colors[0] }), (input) => input.value, (value) => write({ colors: [value, ...now.colors.slice(1)] }))),
      blended && blendPicker((colors) => {
        begin?.();
        write({ colors });
        root.redraw();
      }),
      blended && colorList({ colors: now.colors, make, onChange: setColors, first: now.zone_color ? t("Replaced by the effort zone") : undefined }),
      (kind === "linear" || kind === "conic") && make.slider(t("Direction"), "angle", { min: 0, max: 360, unit: "°" }),
      (kind === "linear" || kind === "conic") && make.whole(t("Turn once every (seconds)"), "turn_s", { min: 0, max: 600, hint: t("0 keeps it still.") }),
      (kind === "solid" || blended) && make.toggle(blended ? t("First color follows the effort zone") : t("Color follows the effort zone"), "zone_color"),
      kind === "picture" && pictureFields({ label: t("Background picture"), url: now.url, onPick: (url) => {
        begin?.();
        write({ url });
      } }),
      kind !== "none" && make.slider(t("Opacity"), "opacity"),
      make.slider(t("Rounded corners"), "radius", { max: 50 }),
      make.number(t("Frame thickness"), "border", { min: 0, max: 500 }),
      make.color(t("Frame color"), "border_color"),
    ];
  });
  return root;
}

/** Several colors in place of the single one of an element. `plain` makes the fields for that one. */
export function gradientFields({ gradient, begin, onChange, plain }) {
  let now = gradient;
  const write = (changes) => {
    now = { ...now, ...changes };
    onChange(now);
  };
  const root = redrawable("field-group", () => {
    const make = controls({ read: () => now, write, begin });
    const structural = controls({ read: () => now, write, begin, done: () => root.redraw() });
    const setColors = (change, redraw) => {
      if (redraw) begin?.();
      write({ colors: change(now.colors) });
      if (redraw) root.redraw();
    };
    return [
      structural.choice(t("Fill"), "kind", [["none", t("One color")], ["linear", t("Gradient")], ["radial", t("Gradient from the center")]], {
        also: () => (now.colors.length < 2 ? { colors: [now.colors[0], "#ffffff"] } : {}),
      }),
      now.kind === "none" ? plain() : [
        blendPicker((colors) => {
          begin?.();
          write({ colors });
          root.redraw();
        }),
        colorList({ colors: now.colors, make, onChange: setColors }),
        now.kind === "linear" && make.slider(t("Direction"), "angle", { min: 0, max: 360, unit: "°" }),
      ],
    ];
  });
  return root;
}
