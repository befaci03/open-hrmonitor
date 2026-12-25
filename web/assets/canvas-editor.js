import { field, h, segmented, select, toast } from "./dom.js";
import { motionFields } from "./motion-fields.js";
import { ANIMATION } from "./motion.js";
import { pictureFields } from "./pictures.js";

const KINDS = {
  text: "Text",
  heart: "Heart",
  trace: "Chart",
  ring: "Ring gauge",
  bar: "Bar gauge",
  zones: "Zone segments",
  box: "Box",
  image: "Picture",
};

const BASE = {
  kind: "text", x: 0, y: 0, w: 100, h: 100, rotation: 0, opacity: 100, color: "#ffffff", zone_color: false,
  shadow: false, animations: [], text: "", font: "Archivo", size: 32, weight: 600, stretch: 100, align: "center",
  stroke: 6, radius: 0, chart: "line", seconds: 60, grid: false, labels: false, fixed_range: false, min: 40, max: 0,
  url: "",
};

const CHARTS = [["line", "Line"], ["area", "Filled area"], ["bars", "Bars"], ["ecg", "Heart monitor"]];

/** What the Add menu offers. Sizes are for a canvas about 420 pixels wide. */
const ADDABLE = [
  ["Heart rate", { text: "{bpm}", w: 180, h: 110, size: 120, weight: 800, stretch: 75, shadow: true }],
  ["Text", { text: "BPM", w: 120, h: 40, size: 32, shadow: true }],
  ["Beating heart", { kind: "heart", w: 90, h: 86, color: "#e8344e", animations: [ANIMATION], shadow: true }],
  ["Chart", { kind: "trace", w: 280, h: 110, color: "#e8344e", stroke: 4, chart: "area", grid: true, labels: true, size: 14 }],
  ["Heart monitor line", { kind: "trace", w: 280, h: 90, color: "#2fd27a", stroke: 3, chart: "ecg", seconds: 5 }],
  ["Ring gauge", { kind: "ring", w: 140, h: 140, color: "#e8344e", stroke: 14 }],
  ["Bar gauge", { kind: "bar", w: 260, h: 16, color: "#e8344e", radius: 8 }],
  ["Zone segments", { kind: "zones", w: 260, h: 14, radius: 7 }],
  ["Box", { kind: "box", w: 200, h: 100, color: "#1d1722", opacity: 70, radius: 16 }],
  ["Picture", { kind: "image", w: 120, h: 120 }],
];

const HANDLES = [[-1, -1], [0, -1], [1, -1], [1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0]];
const SNAP_PX = 6;
const SIDES = { min: 16, max: 3840 };
/** These would look squashed if only one of their sides grew. */
const KEEPS_SHAPE = ["heart", "ring", "image"];

const radians = (degrees) => (degrees * Math.PI) / 180;
const round = (value) => Math.round(value * 10) / 10;

function rotate(x, y, degrees) {
  const angle = radians(degrees);
  return [x * Math.cos(angle) - y * Math.sin(angle), x * Math.sin(angle) + y * Math.cos(angle)];
}

/** Move and scale an element along with its canvas. */
function stretch(element, sx, sy) {
  const s = Math.min(sx, sy);
  const [kx, ky] = KEEPS_SHAPE.includes(element.kind) ? [s, s] : [sx, sy];
  const [w, height] = [Math.max(1, element.w * kx), Math.max(1, element.h * ky)];
  return {
    ...element,
    w: round(w),
    h: round(height),
    x: round((element.x + element.w / 2) * sx - w / 2),
    y: round((element.y + element.h / 2) * sy - height / 2),
    size: Math.max(4, round(element.size * s)),
    stroke: round(element.stroke * s),
    radius: round(element.radius * s),
  };
}

/**
 * Drag-and-drop editor on top of a preview. Layouts are treated as immutable, which makes undo a
 * list of earlier ones.
 */
export class CanvasEditor {
  #frame;
  #panel;
  #layers;
  #layout;
  #onChange;
  #onTry;
  #stretchAlong = true;
  #selected = -1;
  #undo = [];
  #redo = [];
  #overlay;
  #outline;
  #guides;
  #events = new AbortController();

  constructor({ frame, panel, layers, layout, onChange, onTry }) {
    this.#frame = frame;
    this.#panel = panel;
    this.#layers = layers;
    this.#layout = layout;
    this.#onChange = onChange;
    this.#onTry = onTry;

    this.#outline = h(
      "div",
      { class: "outline", hidden: true },
      HANDLES.map(([dx, dy]) => {
        const handle = h("span", { class: "handle", dataset: { dx, dy } });
        handle.style.left = `${(dx + 1) * 50}%`;
        handle.style.top = `${(dy + 1) * 50}%`;
        return handle;
      }),
      h("span", { class: "handle handle-rotate" }),
    );
    this.#guides = h("div", { class: "guides-layer" });
    this.#overlay = h(
      "div",
      { class: "editor-overlay", tabIndex: 0, role: "application", "aria-label": "Canvas. Pick an element in the list, then move it with the arrow keys." },
      this.#guides,
      [[1, 0], [0, 1], [1, 1]].map(([dx, dy]) => h("span", { class: "canvas-handle", title: "Drag to resize the widget", dataset: { dx, dy } })),
      this.#outline,
    );
    const { signal } = this.#events;
    this.#overlay.addEventListener("pointerdown", (event) => this.#press(event), { signal });
    this.#overlay.addEventListener("keydown", (event) => this.#key(event), { signal });
    frame.append(this.#overlay);
    this.#showLayers();
    this.#showPanel();
  }

  destroy() {
    this.#events.abort();
    this.#overlay.remove();
  }

  get #element() {
    return this.#layout.elements[this.#selected];
  }

  /** Canvas pixels per screen pixel. */
  get #zoom() {
    return this.#layout.width / this.#overlay.clientWidth;
  }

  // Changes

  /** Remember the current state, so the change that follows can be undone. */
  #checkpoint() {
    this.#undo.push(this.#layout);
    if (this.#undo.length > 100) this.#undo.shift();
    this.#redo = [];
  }

  #apply(layout) {
    this.#layout = layout;
    this.#onChange(layout);
    this.#showOutline();
  }

  #update(changes) {
    const elements = this.#layout.elements.map((element, index) =>
      index === this.#selected ? { ...element, ...changes } : element);
    this.#apply({ ...this.#layout, elements });
  }

  #restore(from, to) {
    const layout = from.pop();
    if (!layout) return;
    to.push(this.#layout);
    if (this.#selected >= layout.elements.length) this.#selected = -1;
    this.#apply(layout);
    this.#showLayers();
    this.#showPanel();
  }

  #select(index) {
    this.#selected = index;
    this.#showOutline();
    this.#showLayers();
    this.#showPanel();
  }

  #add(template) {
    if (this.#layout.elements.length >= 50) {
      toast("A widget can have at most 50 elements.", "error");
      return;
    }
    this.#checkpoint();
    const { width, height } = this.#layout;
    const element = { ...BASE, ...template };
    const shrink = Math.min(1, width / element.w, height / element.h);
    for (const key of ["w", "h", "size", "stroke"]) element[key] = round(element[key] * shrink);
    element.size = Math.max(4, element.size);
    element.x = round((width - element.w) / 2);
    element.y = round((height - element.h) / 2);
    // Step aside until the spot is free, or new elements would pile up on top of each other.
    const step = round(Math.max(8, Math.min(width, height) / 12));
    const taken = ({ x, y }) => Math.abs(x - element.x) < step / 2 && Math.abs(y - element.y) < step / 2;
    while (this.#layout.elements.some(taken) && element.x + step < width && element.y + step < height) {
      element.x = round(element.x + step);
      element.y = round(element.y + step);
    }
    this.#apply({ ...this.#layout, elements: [...this.#layout.elements, element] });
    this.#select(this.#layout.elements.length - 1);
  }

  #duplicate() {
    if (this.#element) this.#add({ ...this.#element });
  }

  #remove() {
    if (!this.#element) return;
    this.#checkpoint();
    this.#apply({ ...this.#layout, elements: this.#layout.elements.filter((_, index) => index !== this.#selected) });
    this.#select(-1);
  }

  /** Move the selection up (+1) or down (-1) in the stack. */
  #restack(direction) {
    const target = this.#selected + direction;
    if (!this.#element || target < 0 || target >= this.#layout.elements.length) return;
    this.#checkpoint();
    const elements = [...this.#layout.elements];
    [elements[this.#selected], elements[target]] = [elements[target], elements[this.#selected]];
    this.#apply({ ...this.#layout, elements });
    this.#select(target);
  }

  // Pointer and keyboard

  #toCanvas(event) {
    const box = this.#overlay.getBoundingClientRect();
    return [(event.clientX - box.left) * this.#zoom, (event.clientY - box.top) * this.#zoom];
  }

  /** Everything under this point, topmost first. */
  #hits([x, y]) {
    const under = ({ x: left, y: top, w, h: height, rotation }) => {
      const [dx, dy] = rotate(x - left - w / 2, y - top - height / 2, -rotation);
      return Math.abs(dx) <= w / 2 && Math.abs(dy) <= height / 2;
    };
    return this.#layout.elements.flatMap((element, index) => (under(element) ? [index] : [])).reverse();
  }

  #press(event) {
    if (event.button !== 0) return;
    event.preventDefault();
    this.#overlay.focus();
    const edge = event.target.closest(".canvas-handle");
    if (edge) {
      this.#dragCanvas(event, Number(edge.dataset.dx), Number(edge.dataset.dy));
      return;
    }
    const start = this.#toCanvas(event);
    const handle = event.target.closest(".handle");
    let drag;
    let next = -1;
    if (handle?.classList.contains("handle-rotate")) drag = this.#rotateDrag();
    else if (handle) drag = this.#resizeDrag(Number(handle.dataset.dx), Number(handle.dataset.dy));
    else {
      const hits = this.#hits(start);
      const at = hits.indexOf(this.#selected);
      // Whoever selected something means that, also when it lies below something else. Only a click
      // that did not turn into a drag goes on to the next element underneath.
      if (at === -1) this.#select(hits[0] ?? -1);
      else if (hits.length > 1) next = hits[(at + 1) % hits.length];
      if (!hits.length) return;
      drag = this.#moveDrag();
    }

    let moved = false;
    const controller = new AbortController();
    const { signal } = controller;
    this.#overlay.setPointerCapture(event.pointerId);
    this.#overlay.addEventListener("pointermove", (move) => {
      const at = this.#toCanvas(move);
      if (!moved) {
        // A click with a slightly shaky hand is still a click.
        if (Math.hypot(at[0] - start[0], at[1] - start[1]) < 3 * this.#zoom) return;
        moved = true;
        this.#checkpoint();
      }
      drag(at[0] - start[0], at[1] - start[1], move, at);
    }, { signal });
    const end = (event) => {
      controller.abort();
      this.#guides.replaceChildren();
      if (moved) this.#showPanel();
      else if (next !== -1 && event.type === "pointerup") this.#select(next);
    };
    this.#overlay.addEventListener("pointerup", end, { signal });
    this.#overlay.addEventListener("pointercancel", end, { signal });
  }

  /** Show the new size while dragging and apply it on release: the stage zooms to fit the canvas. */
  #dragCanvas(event, sx, sy) {
    const { width, height } = this.#layout;
    const zoom = this.#zoom;
    const ghost = h("div", { class: "canvas-ghost" });
    this.#guides.replaceChildren(ghost);
    let size = [width, height];
    const controller = new AbortController();
    const { signal } = controller;
    this.#overlay.setPointerCapture(event.pointerId);
    this.#overlay.addEventListener("pointermove", (move) => {
      const clamp = (value) => Math.round(Math.min(SIDES.max, Math.max(SIDES.min, value)));
      size = [clamp(width + sx * (move.clientX - event.clientX) * zoom), clamp(height + sy * (move.clientY - event.clientY) * zoom)];
      if (sx && sy && move.shiftKey) size[1] = clamp((size[0] * height) / width);
      ghost.style.width = `${size[0] / zoom}px`;
      ghost.style.height = `${size[1] / zoom}px`;
      ghost.textContent = `${size[0]} × ${size[1]}`;
    }, { signal });
    const end = () => {
      controller.abort();
      this.#guides.replaceChildren();
    };
    this.#overlay.addEventListener("pointerup", () => {
      end();
      this.#resizeCanvas(...size);
    }, { signal });
    this.#overlay.addEventListener("pointercancel", end, { signal });
  }

  #resizeCanvas(width, height) {
    const before = this.#layout;
    if (width === before.width && height === before.height) return;
    this.#checkpoint();
    const elements = this.#stretchAlong
      ? before.elements.map((element) => stretch(element, width / before.width, height / before.height))
      : before.elements;
    this.#apply({ width, height, elements });
    this.#showLayers();
    this.#showPanel();
  }

  #moveDrag() {
    const { x, y, w, h: height } = this.#element;
    return (dx, dy, event) => {
      const [nx, ny] = event.altKey ? [x + dx, y + dy] : this.#snap(x + dx, y + dy, w, height);
      this.#update({ x: round(nx), y: round(ny) });
    };
  }

  #resizeDrag(sx, sy) {
    const { x, y, w, h: height, rotation, size, kind } = this.#element;
    return (dx, dy, event) => {
      const [lx, ly] = rotate(dx, dy, -rotation);
      let nw = Math.max(4, w + lx * sx);
      let nh = Math.max(4, height + ly * sy);
      const corner = sx !== 0 && sy !== 0;
      if (corner && (event.shiftKey || kind === "text")) {
        const scale = Math.max(nw / w, nh / height);
        [nw, nh] = [w * scale, height * scale];
      }
      // Keep the opposite side where it is, even when the element is rotated.
      const [cx, cy] = rotate(((nw - w) * sx) / 2, ((nh - height) * sy) / 2, rotation);
      const changes = {
        w: round(nw),
        h: round(nh),
        x: round(x + w / 2 + cx - nw / 2),
        y: round(y + height / 2 + cy - nh / 2),
      };
      // Corners scale the words along with their box, like in any design tool.
      if (corner && kind === "text") changes.size = Math.max(4, round(size * (nw / w)));
      this.#update(changes);
    };
  }

  #rotateDrag() {
    const { x, y, w, h: height } = this.#element;
    return (_dx, _dy, event, at) => {
      let angle = (Math.atan2(at[1] - y - height / 2, at[0] - x - w / 2) * 180) / Math.PI + 90;
      if (!event.altKey) {
        const near = Math.round(angle / 15) * 15;
        if (Math.abs(near - angle) < 4) angle = near;
      }
      this.#update({ rotation: round(((angle + 540) % 360) - 180) });
    };
  }

  /** Pull edges and centers towards those of the canvas and of the other elements. */
  #snap(x, y, w, height) {
    const others = this.#layout.elements.filter((_, index) => index !== this.#selected);
    const range = SNAP_PX * this.#zoom;
    const align = (position, length, lines) => {
      let best = { distance: range, position, line: null };
      for (const line of lines) {
        for (const offset of [0, length / 2, length]) {
          const distance = Math.abs(position + offset - line);
          if (distance < best.distance) best = { distance, position: line - offset, line };
        }
      }
      return best;
    };
    const { width: cw, height: ch } = this.#layout;
    const across = align(x, w, [0, cw / 2, cw, ...others.flatMap((o) => [o.x, o.x + o.w / 2, o.x + o.w])]);
    const down = align(y, height, [0, ch / 2, ch, ...others.flatMap((o) => [o.y, o.y + o.h / 2, o.y + o.h])]);

    this.#guides.replaceChildren();
    if (across.line !== null) {
      const guide = h("span", { class: "guide guide-vertical" });
      guide.style.left = `${(across.line / cw) * 100}%`;
      this.#guides.append(guide);
    }
    if (down.line !== null) {
      const guide = h("span", { class: "guide guide-horizontal" });
      guide.style.top = `${(down.line / ch) * 100}%`;
      this.#guides.append(guide);
    }
    return [across.position, down.position];
  }

  #key(event) {
    const command = event.ctrlKey || event.metaKey;
    const key = event.key.toLowerCase();
    const arrows = { arrowleft: [-1, 0], arrowright: [1, 0], arrowup: [0, -1], arrowdown: [0, 1] };
    if (command && key === "z" && !event.shiftKey) this.#restore(this.#undo, this.#redo);
    else if (command && (key === "y" || key === "z")) this.#restore(this.#redo, this.#undo);
    else if (command && key === "d") this.#duplicate();
    else if (key === "delete" || key === "backspace") this.#remove();
    else if (key === "escape") this.#select(-1);
    else if (key === "]") this.#restack(1);
    else if (key === "[") this.#restack(-1);
    else if (arrows[key] && this.#element) {
      const step = event.shiftKey ? 10 : 1;
      if (!event.repeat) this.#checkpoint();
      const [dx, dy] = arrows[key];
      this.#update({ x: round(this.#element.x + dx * step), y: round(this.#element.y + dy * step) });
      this.#showPanel();
    } else return;
    event.preventDefault();
  }

  // Panels

  #showOutline() {
    const element = this.#element;
    this.#outline.hidden = !element;
    if (!element) return;
    const { width, height } = this.#layout;
    const { style } = this.#outline;
    style.left = `${(element.x / width) * 100}%`;
    style.top = `${(element.y / height) * 100}%`;
    style.width = `${(element.w / width) * 100}%`;
    style.height = `${(element.h / height) * 100}%`;
    style.transform = `rotate(${element.rotation}deg)`;
  }

  #showLayers() {
    const add = h(
      "details",
      { class: "add-menu" },
      h("summary", { class: "button button-primary" }, "Add element"),
      h("div", { class: "menu" }, ADDABLE.map(([label, template]) =>
        h("button", { type: "button", onclick: () => this.#add(template) }, label))),
    );
    const items = this.#layout.elements.map((element, index) => h(
      "li",
      {},
      h("button", {
        type: "button",
        "aria-pressed": String(index === this.#selected),
        onclick: () => {
          this.#select(index);
          this.#overlay.focus();
        },
      }, element.kind === "text" ? `“${element.text}”` : KINDS[element.kind]),
    ));
    const tool = (label, action, enabled) => h("button", { type: "button", class: "button button-small", disabled: !enabled, onclick: action }, label);
    this.#layers.replaceChildren(
      add,
      h("h2", {}, "Elements"),
      // Topmost first, the way they are stacked on the canvas.
      h("ul", { class: "layer-list" }, items.reverse()),
      h(
        "div",
        { class: "row" },
        tool("Undo", () => this.#restore(this.#undo, this.#redo), this.#undo.length),
        tool("Redo", () => this.#restore(this.#redo, this.#undo), this.#redo.length),
      ),
    );
  }

  /** Connect an input to a property. Dragging a slider is one undo step, not two hundred. */
  #input(input, read, write, target) {
    let editing = false;
    input.addEventListener("input", () => {
      if (!input.checkValidity() || (input.type === "number" && input.value === "")) return;
      if (!editing) {
        editing = true;
        this.#checkpoint();
      }
      write(read(input), target);
    });
    input.addEventListener("change", () => {
      editing = false;
      this.#showLayers();
    });
    return input;
  }

  #showPanel() {
    const element = this.#element;
    this.#panel.replaceChildren(...(element ? this.#elementPanel(element) : this.#canvasPanel()));
  }

  #canvasPanel() {
    const side = (key) => {
      const input = h("input", { type: "number", ...SIDES, step: 1, value: this.#layout[key] });
      // On change, not on input: half a number would squash everything on its way.
      input.addEventListener("change", () => {
        if (!input.checkValidity() || input.value === "") return;
        this.#resizeCanvas(...["width", "height"].map((other) => (other === key ? Number(input.value) : this.#layout[other])));
      });
      return input;
    };
    const along = h("input", { type: "checkbox", checked: this.#stretchAlong });
    along.addEventListener("change", () => { this.#stretchAlong = along.checked; });
    return [
      h("h2", {}, "Widget size"),
      h("div", { class: "pair-fields" }, field("Width", side("width")), field("Height", side("height"))),
      field("Resize the elements too", along),
      h("p", { class: "hint" }, "You can also drag the edges of the canvas. Hold Shift to keep its proportions."),
      h("p", { class: "hint" }, "Click an element to edit it. Drag to move, use the corners to resize and the round handle to rotate. Hold Alt to turn off snapping."),
    ];
  }

  #elementPanel(element) {
    const { kind } = element;
    const set = (key) => (value) => this.#update({ [key]: value });
    const number = (key, min, max, step = 1) => this.#input(
      h("input", { type: "number", min, max, step: "any", value: element[key], dataset: { step } }),
      (input) => Number(input.value),
      set(key),
    );
    const slider = (key, min, max, step = 1) => this.#input(
      h("input", { type: "range", min, max, step, value: element[key] }),
      (input) => Number(input.value),
      set(key),
    );
    const check = (key) => this.#input(h("input", { type: "checkbox", checked: element[key] }), (input) => input.checked, set(key));
    const text = (key, props) => this.#input(h("input", { value: element[key], ...props }), (input) => input.value, set(key));
    const color = () => this.#input(h("input", { type: "color", value: element.color }), (input) => input.value, set("color"));

    const fields = [h("h2", {}, KINDS[kind])];

    if (kind === "text") {
      fields.push(
        field("Text", text("text", { maxLength: 200 })),
        h("div", { class: "chips", role: "group", "aria-label": "Insert a value" }, ["bpm", "min", "avg", "max", "zone", "zone_name", "percent"].map((name) =>
          h("button", { type: "button", onclick: () => {
            this.#checkpoint();
            this.#update({ text: `${this.#element.text}{${name}}`.slice(0, 200) });
            this.#showLayers();
            this.#showPanel();
          } }, `{${name}}`))),
        field("Size", number("size", 4, 4000)),
        field("Weight", slider("weight", 100, 900, 10)),
        field("Letter width", slider("stretch", 62, 125)),
        segmented("Alignment", [["left", "Left"], ["center", "Center"], ["right", "Right"]], element.align, (value) => {
          this.#checkpoint();
          this.#update({ align: value });
        }),
        field("Font", text("font", { maxLength: 64, pattern: "[\\p{L}\\p{N} _\\-]*" }), "Archivo is built in. Other fonts must be installed on the computer that runs OBS."),
      );
    }
    if (kind === "trace") {
      const style = select(CHARTS, element.chart);
      style.addEventListener("change", () => {
        this.#checkpoint();
        // A minute of heartbeats is a hedge, not a heart monitor.
        const seconds = style.value === "ecg" ? Math.min(element.seconds, 6) : element.chart === "ecg" ? 60 : element.seconds;
        this.#update({ chart: style.value, seconds });
        this.#showPanel();
      });
      fields.push(
        field("Style", style, element.chart === "ecg" ? "Drawn from your heart rate. It is not a real ECG." : undefined),
        field("Time span (seconds)", number("seconds", 3, 300)),
        field("Grid", check("grid")),
      );
      if (element.chart !== "ecg") {
        const fixed = check("fixed_range");
        fixed.addEventListener("change", () => this.#showPanel());
        fields.push(field("Numbers", check("labels")), field("Number size", number("size", 4, 4000)), field("Fixed range", fixed, "Otherwise the chart zooms in on your readings."));
      }
    }
    if (kind === "trace" || kind === "ring") fields.push(field("Thickness", number("stroke", 0, 500)));
    if (kind === "ring" || kind === "bar" || (kind === "trace" && element.fixed_range && element.chart !== "ecg")) {
      fields.push(h("div", { class: "pair-fields" }, field("Starts at (BPM)", number("min", 0, 250)), field("Ends at (BPM)", number("max", 0, 250))));
      fields.push(h("p", { class: "hint" }, "An end of 0 stands for your maximum heart rate."));
    }
    if (["box", "bar", "zones", "image"].includes(kind)) fields.push(field("Corner radius", number("radius", 0, 4000)));
    if (kind === "image" || kind === "heart") {
      const selected = this.#selected;
      fields.push(pictureFields({
        label: kind === "heart" ? "Your own heart picture" : "Picture",
        url: element.url,
        onPick: (url) => {
          // The selection may have moved on while the file was on its way.
          if (this.#selected !== selected) return;
          this.#checkpoint();
          this.#update({ url });
          if (kind === "heart") this.#showPanel();
        },
      }));
    }
    if (kind === "zones") fields.push(h("p", { class: "hint" }, "Zone colors are set on the Settings page."));
    else if (kind !== "image" && !element.url) {
      fields.push(field("Color", color()), field("Use the color of the effort zone", check("zone_color")));
    }
    fields.push(
      field("Opacity", slider("opacity", 0, 100)),
      field("Shadow", check("shadow")),
      motionFields({
        animations: element.animations,
        begin: () => this.#checkpoint(),
        onChange: (animations) => this.#update({ animations }),
        onTry: this.#onTry,
      }),
      h(
        "details",
        {},
        h("summary", {}, "Position and size"),
        h("div", { class: "pair-fields" }, field("X", number("x", -8000, 8000)), field("Y", number("y", -8000, 8000)), field("Width", number("w", 1, 8000)), field("Height", number("h", 1, 8000)), field("Rotation", number("rotation", -360, 360))),
      ),
      h(
        "div",
        { class: "row" },
        h("button", { type: "button", class: "button button-small", onclick: () => this.#restack(1) }, "Bring forward"),
        h("button", { type: "button", class: "button button-small", onclick: () => this.#restack(-1) }, "Send back"),
        h("button", { type: "button", class: "button button-small", onclick: () => this.#duplicate() }, "Duplicate"),
        h("button", { type: "button", class: "button button-small button-quiet", onclick: () => this.#remove() }, "Delete"),
      ),
    );
    return fields;
  }
}
