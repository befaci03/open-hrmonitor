import { field, h, segmented, select } from "./dom.js";

/**
 * Makes form fields that edit the properties of an object somewhere else. `read` returns the current
 * object and `write` gets the changes. `begin` runs once before a series of changes that belong together,
 * so that dragging a slider is one undo step and not two hundred. `done` runs when the series is over.
 */
export function controls({ read, write, begin = () => {}, done = () => {} }) {
  function live(input, parse, apply) {
    let editing = false;
    input.addEventListener("input", () => {
      if (!input.checkValidity() || (input.type === "number" && input.value === "")) return;
      if (!editing) begin();
      editing = true;
      apply(parse(input));
    });
    input.addEventListener("change", () => {
      editing = false;
      done();
    });
    return input;
  }

  const toNumber = (scale = 1) => (input) => Number(input.value) * scale;
  const make = {
    live,
    /** `scale` turns what is stored into what is shown, for example milliseconds into seconds. */
    number(label, key, { min, max, hint, scale = 1, step = "any" } = {}) {
      const input = h("input", { type: "number", min, max, step, value: read()[key] / scale });
      return field(label, live(input, toNumber(scale), (value) => write({ [key]: value })), hint);
    },
    whole(label, key, options) {
      return make.number(label, key, { ...options, step: 1 });
    },
    /** A slider with the number next to it, for those who know what they want. */
    slider(label, key, { min = 0, max = 100, step = 1, unit = "%", hint } = {}) {
      const range = h("input", { type: "range", min, max, step, value: read()[key] });
      const exact = h("input", { type: "number", class: "slider-number", min, max, step: "any", value: read()[key], "aria-label": `${label}, exact` });
      const apply = (value, other) => {
        other.value = value;
        write({ [key]: value });
      };
      live(range, toNumber(), (value) => apply(value, exact));
      live(exact, toNumber(), (value) => apply(value, range));
      const row = h("div", { class: "slider" }, range, exact, unit && h("span", { "aria-hidden": "true" }, unit));
      range.id = `slider-${key}-${++count}`;
      const note = hint && h("small", {}, hint);
      return h("div", { class: "field" }, h("label", { htmlFor: range.id }, label), row, note);
    },
    toggle(label, key, hint) {
      const input = h("input", { type: "checkbox", checked: read()[key] });
      return field(label, live(input, () => input.checked, (value) => write({ [key]: value })), hint);
    },
    color(label, key, hint) {
      const input = h("input", { type: "color", value: read()[key], list: "palette" });
      return field(label, live(input, () => input.value, (value) => write({ [key]: value })), hint);
    },
    text(label, key, { hint, ...props } = {}) {
      const input = h("input", { value: read()[key], ...props });
      return field(label, live(input, () => input.value, (value) => write({ [key]: value })), hint);
    },
    /** `also` returns further changes that go along with a choice. */
    choice(label, key, options, { hint, also = () => ({}) } = {}) {
      const input = select(options, read()[key]);
      input.addEventListener("change", () => {
        begin();
        write({ [key]: typeof read()[key] === "number" ? Number(input.value) : input.value, ...also(input.value) });
        done();
      });
      return field(label, input, hint);
    },
    buttons(label, key, options) {
      return segmented(label, options, read()[key], (value) => {
        begin();
        write({ [key]: value });
        done();
      });
    },
  };
  return make;
}
let count = 0;

/** Rebuild part of a panel whenever a choice changes which fields make sense. */
export function redrawable(className, build) {
  const root = h("div", { class: className });
  root.redraw = () => root.replaceChildren(...build().flat(Infinity).filter(Boolean));
  root.redraw();
  return root;
}

/** Fields that few people need, out of the way of everyone else. Stays open while someone works in there. */
const opened = new Set();
export function more(title, name, ...children) {
  const details = h("details", { class: "more", open: opened.has(name) }, h("summary", {}, title), h("div", { class: "field-group" }, ...children));
  details.addEventListener("toggle", () => (details.open ? opened.add(name) : opened.delete(name)));
  return details;
}
