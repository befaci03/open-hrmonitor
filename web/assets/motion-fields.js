import { controls } from "./controls.js";
import { h, toast } from "./dom.js";
import { t } from "./i18n.js";
import { ANIMATION, EFFECTS, FRAME, Motion } from "./motion.js";
import { shapePath, svg } from "./paint.js";

const TIMINGS = [
  ["heart", t("With the heartbeat")],
  ["stages", t("Faster in stages")],
  ["fixed", t("Always the same speed")],
  ["appear", t("Once, when it appears")],
  ["change", t("When the number changes")],
  ["zone", t("When the effort zone changes")],
  ["event", t("When another app triggers it")],
];
const EASINGS = [["auto", t("Suits the movement")], ["smooth", t("Smooth")], ["linear", t("Constant speed")], ["springy", t("Springy")], ["jumpy", t("In jumps")]];
const FRAME_FIELDS = [
  ["at", t("At %"), 0, 100],
  ["scale", t("Size %"), 0, 1000],
  ["x", t("Right %"), -1000, 1000],
  ["y", t("Down %"), -1000, 1000],
  ["rotate", t("Turn °"), -3600, 3600],
  ["skew", t("Slant °"), -80, 80],
  ["opacity", t("Opacity %"), 0, 100],
  ["scale_x", t("Width %"), -1000, 1000],
  ["scale_y", t("Height %"), -1000, 1000],
  ["blur", t("Blur"), 0, 100],
  ["hue", t("Hue °"), -3600, 3600],
  ["brightness", t("Light %"), 0, 1000],
];
const OWN = t("My own movement");

const labelOf = (options, value) => options.find(([key]) => key === value)[1];
const effectName = (effect) => (EFFECTS[effect] ? t(EFFECTS[effect].label) : OWN);

/** Every movement as a little heart that shows it while the pointer or the focus is on it. */
function effectPicker(current, onPick) {
  const groups = Map.groupBy(Object.entries(EFFECTS), ([, { group }]) => group);
  const tile = (effect, label) => {
    const heart = svg("path", { d: shapePath("heart", 26, 25), fill: "currentColor" });
    const layer = svg("g", {}, heart);
    layer.style.transformOrigin = "13px 12.5px";
    const button = h("button", { type: "button", "aria-pressed": String(effect === current), onclick: () => onPick(effect) }, svg("svg", { viewBox: "-8 -9 42 43", "aria-hidden": "true" }, layer), h("span", {}, label));
    if (EFFECTS[effect]) {
      const motion = new Motion(layer, { w: 26, h: 25 }, { ...ANIMATION, effect, timing: "fixed" }, () => ({ bpm: 80, percent: 50 }));
      for (const type of ["pointerenter", "focus"]) button.addEventListener(type, () => motion.start());
      for (const type of ["pointerleave", "blur"]) button.addEventListener(type, () => motion.stop());
    }
    return button;
  };
  return h("div", { class: "effect-picker" }, [...groups].map(([name, effects]) => [
    h("h4", {}, t(name)),
    h("div", { class: "effect-tiles", role: "group", "aria-label": t(name) }, effects.map(([effect, { label }]) => tile(effect, t(label)))),
  ]), h("div", { class: "effect-tiles" }, tile("custom", OWN)));
}

/**
 * Editor for the animations of an element. `begin` runs before each change that should become one
 * undo step, `onChange` gets the new list, `onTry` plays an event in the preview.
 */
export function motionFields({ animations, begin = () => {}, onChange, onTry }) {
  const root = h("div", { class: "motions" });
  let list = animations;
  let open = list.length === 1 ? 0 : -1;
  let picking = -1;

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

  function pickEffect(index, effect) {
    const { effect: before, frames } = list[index];
    const changes = { effect };
    // An empty list of steps would not move at all, so start from the previous movement.
    if (effect === "custom" && !frames.length) {
      changes.frames = EFFECTS[before].frames.map((frame) => ({ ...FRAME, ...frame }));
      if (EFFECTS[before].linear) changes.easing = "linear";
    }
    if (EFFECTS[effect]?.group === "Entrance" && list[index].timing === "heart") changes.timing = "appear";
    picking = -1;
    patch(index, changes);
  }

  function timingField(make, animation, index) {
    return make.choice(t("When"), "timing", TIMINGS, { also: (timing) => {
      open = index;
      if (timing === "stages" && !animation.stages.length) return { stages: [{ from: 100, duration_ms: 600 }, { from: 140, duration_ms: 350 }] };
      if (timing === "event" && !animation.event) return { event: "cheer" };
      return {};
    } });
  }

  const seconds = { min: 0.1, max: 60, scale: 1000 };

  function stageFields(make, animation, index) {
    const row = (stage, at) => {
      const one = controls({
        read: () => list[index].stages[at],
        write: (changes) => update(index, { stages: list[index].stages.map((old, position) => (position === at ? { ...old, ...changes } : old)) }),
        begin,
      });
      return h(
        "div",
        { class: "stage-row" },
        one.whole(t("From (BPM)"), "from", { min: 0, max: 250 }),
        one.number(t("Seconds"), "duration_ms", seconds),
        removeButton(t`Remove stage ${at + 1}`, () => patch(index, { stages: animation.stages.filter((_, position) => position !== at) }), "✕"),
      );
    };
    return [
      make.number(t("Below the first stage, a cycle takes (seconds)"), "duration_ms", seconds),
      animation.stages.map(row),
      animation.stages.length < 10 && h("button", {
        type: "button",
        class: "button button-small",
        onclick: () => {
          const last = list[index].stages.at(-1) ?? { from: 80, duration_ms: list[index].duration_ms };
          patch(index, { stages: [...list[index].stages, { from: Math.min(250, last.from + 20), duration_ms: Math.max(100, Math.round(last.duration_ms * 0.75)) }] });
        },
      }, t("Add stage")),
    ];
  }

  function frameFields(animation, index) {
    const row = (frame, at) => {
      const one = controls({
        read: () => list[index].frames[at],
        write: (changes) => update(index, { frames: list[index].frames.map((old, position) => (position === at ? { ...old, ...changes } : old)) }),
        begin,
      });
      return h(
        "div",
        { class: "frame-row", role: "group", "aria-label": t`Step ${at + 1}` },
        FRAME_FIELDS.map(([key, label, min, max]) => one.number(label, key, { min, max })),
        removeButton(t`Remove step ${at + 1}`, () => patch(index, { frames: animation.frames.filter((_, position) => position !== at) }), "✕"),
      );
    };
    return [
      h("p", { class: "hint" }, t("Each step says where the element is at some point of the cycle, compared to its normal place.")),
      animation.frames.map((frame, at) => row({ ...FRAME, ...frame }, at)),
      animation.frames.length < 20 && h("button", {
        type: "button",
        class: "button button-small",
        onclick: () => {
          const { frames } = list[index];
          patch(index, { frames: [...frames, { ...FRAME, at: Math.min(100, (frames.at(-1)?.at ?? -25) + 25) }] });
        },
      }, t("Add step")),
    ];
  }

  function animationFields(animation, index) {
    const { effect, timing } = animation;
    const read = () => list[index];
    const make = controls({ read, write: (changes) => update(index, changes), begin });
    const structural = controls({ read, write: (changes) => update(index, changes), begin, done: render });
    const once = ["event", "appear", "change", "zone"].includes(timing);
    const details = h(
      "details",
      { class: "motion", open: index === open },
      h("summary", {}, `${effectName(effect)}, ${labelOf(TIMINGS, timing).toLowerCase()}`),
      h("div", { class: "field" }, h("span", { class: "label" }, t("Movement")), h("button", { type: "button", class: "button effect-button", "aria-expanded": String(picking === index), onclick: () => {
        picking = picking === index ? -1 : index;
        open = index;
        render();
      } }, effectName(effect))),
      picking === index && effectPicker(effect, (picked) => pickEffect(index, picked)),
      timingField(structural, animation, index),
      timing === "heart" && make.whole(t("Heartbeats per cycle"), "beats", { min: 1, max: 32 }),
      timing === "stages" && stageFields(make, animation, index),
      timing === "event" && make.text(t("Event name"), "event", { maxLength: 32, pattern: "[a-z0-9_\\-]+", required: true, spellcheck: false, hint: t("Lowercase letters, digits and dashes. Put it at the end of the trigger link further down this page.") }),
      (timing === "fixed" || once) && make.number(t("One cycle takes (seconds)"), "duration_ms", seconds),
      once && make.whole(t("Repeat"), "repeat", { min: 1, max: 100 }),
      timing === "event" && make.toggle(t("Hide the element until then"), "only_during_event"),
      timing === "event" && h("button", { type: "button", class: "button button-small", onclick: () => onTry(list[index].event) }, t("Try it")),
      make.slider(t("Strength"), "strength", { min: 10, max: 300, step: 5 }),
      make.toggle(t("Stronger at a higher heart rate"), "intensify"),
      effect === "custom" && frameFields(animation, index),
      h(
        "details",
        { class: "more" },
        h("summary", {}, t("More options")),
        h(
          "div",
          { class: "field-group" },
          make.choice(t("Flow"), "easing", EASINGS),
          make.number(t("Start later by (seconds)"), "delay_ms", { min: 0, max: 60, scale: 1000, hint: t("Lets several elements take turns.") }),
          make.toggle(t("Play backwards"), "reverse"),
          h("div", { class: "pair-fields" }, make.whole(t("Only from (BPM)"), "only_from", { min: 0, max: 250 }), make.whole(t("Only up to (BPM)"), "only_to", { min: 0, max: 250 })),
          h("p", { class: "hint" }, t("0 means no limit.")),
        ),
      ),
      removeButton(t("Remove animation"), () => {
        open = -1;
        restructure(list.filter((_, position) => position !== index));
      }),
    );
    details.addEventListener("toggle", (event) => {
      if (event.target !== details) return;
      if (details.open) open = index;
      else if (open === index) open = -1;
    });
    return details;
  }

  function render() {
    root.replaceChildren(
      h("h3", {}, t("Animations")),
      ...list.map(animationFields),
      h("button", {
        type: "button",
        class: "button button-small",
        onclick: () => {
          if (list.length >= 4) return toast(t("An element can have at most 4 animations."), "error");
          open = list.length;
          picking = list.length;
          restructure([...list, { ...ANIMATION, effect: list.length ? "float" : "beat", timing: list.length ? "fixed" : "heart", duration_ms: list.length ? 3000 : 1000 }]);
        },
      }, t("Add animation")),
    );
  }
  render();
  return root;
}

function removeButton(label, onclick, text = label) {
  return h("button", { type: "button", class: "button button-small button-quiet", "aria-label": label, onclick }, text);
}
