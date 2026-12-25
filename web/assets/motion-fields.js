import { field, h, select, toast } from "./dom.js";
import { ANIMATION, EFFECTS } from "./motion.js";

const TIMINGS = [
  ["heart", "Once per heartbeat"],
  ["stages", "Faster in stages"],
  ["fixed", "Always the same speed"],
  ["event", "When another app triggers it"],
];
const EFFECT_OPTIONS = [...Object.entries(EFFECTS).map(([key, { label }]) => [key, label]), ["custom", "My own movement"]];
const FRAME = { at: 0, scale: 100, x: 0, y: 0, rotate: 0, skew: 0, opacity: 100 };
const FRAME_FIELDS = [
  ["at", "At %", 0, 100],
  ["scale", "Size %", 0, 1000],
  ["x", "Right %", -1000, 1000],
  ["y", "Down %", -1000, 1000],
  ["rotate", "Turn °", -3600, 3600],
  ["skew", "Slant °", -80, 80],
  ["opacity", "Opacity %", 0, 100],
];

const labelOf = (options, value) => options.find(([key]) => key === value)[1];

/**
 * Editor for the animations of an element. `begin` runs before each change that should become one
 * undo step, `onChange` gets the new list, `onTry` plays an event in the preview.
 */
export function motionFields({ animations, begin = () => {}, onChange, onTry }) {
  const root = h("div", { class: "motions" });
  let list = animations;
  let open = list.length === 1 ? 0 : -1;

  const update = (index, changes) => {
    list = list.map((animation, position) => (position === index ? { ...animation, ...changes } : animation));
    onChange(list);
  };
  /** For changes that show or hide other fields. */
  const restructure = (next) => {
    begin();
    list = next;
    onChange(list);
    render();
  };
  const patch = (index, changes) => {
    open = index;
    restructure(list.map((animation, position) => (position === index ? { ...animation, ...changes } : animation)));
  };

  /** Typing a number or dragging a slider is one undo step. */
  function live(input, write) {
    let editing = false;
    input.addEventListener("input", () => {
      if (!input.checkValidity() || (input.type === "number" && input.value === "")) return;
      if (!editing) begin();
      editing = true;
      write(input.type === "checkbox" ? input.checked : input.type === "text" ? input.value : Number(input.value));
    });
    input.addEventListener("change", () => { editing = false; });
    return input;
  }
  const seconds = (value, write) => live(
    h("input", { type: "number", min: 0.1, max: 60, step: "any", value: value / 1000 }),
    (typed) => write(Math.round(typed * 1000)),
  );
  const check = (index, key) => live(h("input", { type: "checkbox", checked: list[index][key] }), (value) => update(index, { [key]: value }));
  const pick = (options, index, key) => {
    const control = select(options, list[index][key]);
    control.addEventListener("change", () => {
      const changes = { [key]: control.value };
      // An empty list of steps would not move at all, so start from the previous movement.
      if (control.value === "custom" && !list[index].frames.length) {
        changes.frames = EFFECTS[list[index].effect].frames.map((frame) => ({ ...FRAME, ...frame }));
        changes.linear = Boolean(EFFECTS[list[index].effect].linear);
      }
      if (control.value === "stages" && !list[index].stages.length) {
        changes.stages = [{ from: 100, duration_ms: 600 }, { from: 140, duration_ms: 350 }];
      }
      if (control.value === "event" && !list[index].event) changes.event = "cheer";
      patch(index, changes);
    });
    return control;
  };

  function stageFields(animation, index) {
    const write = (row, changes) => update(index, {
      stages: list[index].stages.map((stage, position) => (position === row ? { ...stage, ...changes } : stage)),
    });
    return [
      field("Below the first stage, a cycle takes (seconds)", seconds(animation.duration_ms, (duration_ms) => update(index, { duration_ms }))),
      ...animation.stages.map((stage, row) => h(
        "div",
        { class: "stage-row" },
        field("From (BPM)", live(h("input", { type: "number", min: 0, max: 250, value: stage.from }), (from) => write(row, { from: Math.round(from) }))),
        field("Seconds", seconds(stage.duration_ms, (duration_ms) => write(row, { duration_ms }))),
        removeButton(`Remove stage ${row + 1}`, () => patch(index, { stages: animation.stages.filter((_, position) => position !== row) }), "✕"),
      )),
      animation.stages.length < 10 && h("button", {
        type: "button",
        class: "button button-small",
        onclick: () => {
          const last = list[index].stages.at(-1) ?? { from: 80, duration_ms: list[index].duration_ms };
          patch(index, { stages: [...list[index].stages, { from: Math.min(250, last.from + 20), duration_ms: Math.max(100, Math.round(last.duration_ms * 0.75)) }] });
        },
      }, "Add stage"),
    ];
  }

  function eventFields(animation, index) {
    const name = live(h("input", { type: "text", value: animation.event, maxLength: 32, pattern: "[a-z0-9_\\-]+", required: true, spellcheck: false }), (event) => update(index, { event }));
    return [
      field("Event name", name, "Lowercase letters, digits and dashes. Put it at the end of the trigger link further down this page."),
      field("One cycle takes (seconds)", seconds(animation.duration_ms, (duration_ms) => update(index, { duration_ms }))),
      field("Repeat", live(h("input", { type: "number", min: 1, max: 100, value: animation.repeat }), (repeat) => update(index, { repeat: Math.round(repeat) }))),
      field("Hide the element until then", check(index, "only_during_event")),
      h("button", { type: "button", class: "button button-small", onclick: () => onTry(list[index].event) }, "Try it"),
    ];
  }

  function frameFields(animation, index) {
    const write = (row, key, value) => update(index, {
      frames: list[index].frames.map((frame, position) => (position === row ? { ...frame, [key]: value } : frame)),
    });
    return [
      h("p", { class: "hint" }, "Each step says where the element is at some point of the cycle, compared to its normal place."),
      ...animation.frames.map((frame, row) => h(
        "div",
        { class: "frame-row", role: "group", "aria-label": `Step ${row + 1}` },
        FRAME_FIELDS.map(([key, label, min, max]) =>
          field(label, live(h("input", { type: "number", min, max, step: "any", value: frame[key] }), (value) => write(row, key, value)))),
        removeButton(`Remove step ${row + 1}`, () => patch(index, { frames: animation.frames.filter((_, position) => position !== row) }), "✕"),
      )),
      animation.frames.length < 20 && h("button", {
        type: "button",
        class: "button button-small",
        onclick: () => {
          const frames = list[index].frames;
          patch(index, { frames: [...frames, { ...FRAME, at: Math.min(100, (frames.at(-1)?.at ?? -25) + 25) }] });
        },
      }, "Add step"),
      field("Constant speed between steps", check(index, "linear")),
    ];
  }

  function animationFields(animation, index) {
    const { effect, timing } = animation;
    const details = h(
      "details",
      { class: "motion", open: index === open },
      h("summary", {}, `${labelOf(EFFECT_OPTIONS, effect)}, ${labelOf(TIMINGS, timing).toLowerCase()}`),
      field("Movement", pick(EFFECT_OPTIONS, index, "effect")),
      field("Speed", pick(TIMINGS, index, "timing")),
      timing === "stages" && stageFields(animation, index),
      timing === "fixed" && field("One cycle takes (seconds)", seconds(animation.duration_ms, (duration_ms) => update(index, { duration_ms }))),
      timing === "event" && eventFields(animation, index),
      field("Strength", live(h("input", { type: "range", min: 10, max: 300, step: 5, value: animation.strength }), (strength) => update(index, { strength }))),
      field("Stronger at a higher heart rate", check(index, "intensify")),
      effect === "custom" && frameFields(animation, index),
      removeButton("Remove animation", () => {
        open = -1;
        restructure(list.filter((_, position) => position !== index));
      }),
    );
    details.addEventListener("toggle", () => {
      if (details.open) open = index;
      else if (open === index) open = -1;
    });
    return details;
  }

  function render() {
    root.replaceChildren(
      h("h3", {}, "Animations"),
      ...list.map(animationFields),
      h("button", {
        type: "button",
        class: "button button-small",
        onclick: () => {
          if (list.length >= 4) return toast("An element can have at most 4 animations.", "error");
          open = list.length;
          restructure([...list, { ...ANIMATION, effect: list.length ? "float" : "beat", timing: list.length ? "fixed" : "heart" }]);
        },
      }, "Add animation"),
    );
  }
  render();
  return root;
}

function removeButton(label, onclick, text = label) {
  return h("button", { type: "button", class: "button button-small button-quiet", "aria-label": label, onclick }, text);
}
