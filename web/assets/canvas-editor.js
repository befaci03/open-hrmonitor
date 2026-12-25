import { field, h, toast } from "./dom.js";
import { elementPanel } from "./element-panel.js";
import { ADDABLE, BASE, KINDS, boundsOf, boundsOfAll, nameOf, rotate, round, stretch } from "./elements.js";
import { t } from "./i18n.js";
import { icon } from "./icons.js";
import { backgroundFields } from "./paint-fields.js";

const HANDLES = [[-1, -1], [0, -1], [1, -1], [1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0]];
const SNAP_PX = 6;
const SIDES = { min: 16, max: 3840 };
const MAX_ELEMENTS = 50;
const ZOOMS = [0.5, 0.75, 1, 1.5, 2, 3, 4];
/** Copies survive in here, so they can be pasted into another widget. */
const CLIPBOARD = "hrm-copied-elements";
const PREFERENCES = "hrm-editor";

function readStore(key, fallback) {
  try {
    return JSON.parse(localStorage.getItem(key)) ?? fallback;
  } catch {
    return fallback;
  }
}

/**
 * Drag-and-drop editor on top of a preview. Layouts are treated as immutable, which makes undo a
 * list of earlier ones.
 */
export class CanvasEditor {
  #frame;
  #panel;
  #layers;
  #bar;
  #layout;
  #onChange;
  #onTry;
  #stretchAlong = true;
  /** Places of the selected elements in the list. */
  #picked = [];
  #undo = [];
  #redo = [];
  #overlay;
  #outline;
  #others;
  #guides;
  #grid;
  #menu = null;
  #scale = 1;
  #preferences = { snap: true, grid: 0, ...readStore(PREFERENCES, {}) };
  #events = new AbortController();

  constructor({ frame, panel, layers, bar, layout, onChange, onTry }) {
    this.#frame = frame;
    this.#panel = panel;
    this.#layers = layers;
    this.#bar = bar;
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
    this.#others = h("div", { class: "guides-layer" });
    this.#guides = h("div", { class: "guides-layer" });
    this.#grid = h("div", { class: "canvas-grid", hidden: true });
    this.#overlay = h(
      "div",
      { class: "editor-overlay", tabIndex: 0, role: "application", "aria-label": t("Canvas. Pick an element in the list, then move it with the arrow keys.") },
      this.#grid,
      this.#others,
      this.#guides,
      [[1, 0], [0, 1], [1, 1]].map(([dx, dy]) => h("span", { class: "canvas-handle", title: t("Drag to resize the widget"), dataset: { dx, dy } })),
      this.#outline,
    );
    const { signal } = this.#events;
    this.#overlay.addEventListener("pointerdown", (event) => this.#press(event), { signal });
    this.#overlay.addEventListener("keydown", (event) => this.#key(event), { signal });
    this.#overlay.addEventListener("dblclick", () => {
      if (this.#element?.kind === "text") this.#panel.querySelector("[data-main]")?.select();
    }, { signal });
    this.#overlay.addEventListener("contextmenu", (event) => this.#openMenu(event), { signal });
    frame.parentElement.addEventListener("wheel", (event) => {
      if (!event.ctrlKey && !event.metaKey) return;
      event.preventDefault();
      this.#zoomBy(event.deltaY < 0 ? 1 : -1);
    }, { signal, passive: false });
    document.addEventListener("pointerdown", (event) => {
      if (!this.#menu?.contains(event.target)) this.#closeMenu();
    }, { signal, capture: true });
    frame.append(this.#overlay);
    this.#showGrid();
    this.#showLayers();
    this.#showPanel();
  }

  destroy() {
    this.#closeMenu();
    this.#zoomTo(1);
    this.#events.abort();
    this.#overlay.remove();
    this.#bar.replaceChildren();
  }

  /** The selected element, if there is exactly one. */
  get #element() {
    return this.#picked.length === 1 ? this.#layout.elements[this.#picked[0]] : undefined;
  }

  get #chosen() {
    return this.#picked.map((index) => this.#layout.elements[index]);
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

  /** Replace the selected elements by what `change` makes of them. */
  #change(change) {
    const picked = new Set(this.#picked);
    this.#apply({ ...this.#layout, elements: this.#layout.elements.map((element, index) => (picked.has(index) ? change(element, index) : element)) });
  }

  #restore(from, to) {
    const layout = from.pop();
    if (!layout) return;
    to.push(this.#layout);
    this.#picked = this.#picked.filter((index) => index < layout.elements.length);
    this.#apply(layout);
    this.#refresh();
  }

  #refresh() {
    this.#showOutline();
    this.#showLayers();
    this.#showPanel();
  }

  #select(...indexes) {
    this.#picked = [...new Set(indexes)];
    this.#refresh();
  }

  #toggle(index) {
    this.#select(...(this.#picked.includes(index) ? this.#picked.filter((other) => other !== index) : [...this.#picked, index]));
  }

  /** Put new elements on top and select them. */
  #insert(elements) {
    if (this.#layout.elements.length + elements.length > MAX_ELEMENTS) {
      toast(t`A widget can have at most ${MAX_ELEMENTS} elements.`, "error");
      return;
    }
    this.#checkpoint();
    const { length } = this.#layout.elements;
    this.#apply({ ...this.#layout, elements: [...this.#layout.elements, ...elements] });
    this.#select(...elements.map((_, index) => length + index));
  }

  #add(template) {
    const { width, height } = this.#layout;
    let element = { ...BASE, ...template };
    const shrink = Math.min(1, width / element.w, height / element.h);
    if (shrink < 1) element = stretch(element, shrink, shrink);
    element.x = round((width - element.w) / 2);
    element.y = round((height - element.h) / 2);
    this.#insert([this.#stepAside(element)]);
  }

  /** Find a free spot, or new elements would pile up on top of each other. */
  #stepAside(element) {
    const { width, height, elements } = this.#layout;
    const step = round(Math.max(8, Math.min(width, height) / 12));
    const next = { ...element };
    const taken = ({ x, y }) => Math.abs(x - next.x) < step / 2 && Math.abs(y - next.y) < step / 2;
    while (elements.some(taken) && next.x + step + next.w / 2 < width && next.y + step + next.h / 2 < height) {
      next.x = round(next.x + step);
      next.y = round(next.y + step);
    }
    return next;
  }

  #duplicate() {
    if (this.#picked.length) this.#insert(this.#chosen.map((element) => this.#stepAside({ ...element, locked: false })));
  }

  #copy() {
    if (!this.#picked.length) return;
    localStorage.setItem(CLIPBOARD, JSON.stringify(this.#chosen));
    toast(t("Copied. You can paste it into other widgets as well."));
  }

  #paste() {
    const copied = readStore(CLIPBOARD, []);
    if (Array.isArray(copied) && copied.length) this.#insert(copied.map((element) => this.#stepAside({ ...BASE, ...element })));
  }

  #remove() {
    if (!this.#picked.length) return;
    this.#checkpoint();
    const gone = new Set(this.#picked);
    this.#picked = [];
    this.#apply({ ...this.#layout, elements: this.#layout.elements.filter((_, index) => !gone.has(index)) });
    this.#refresh();
  }

  #set(changes, indexes = this.#picked) {
    this.#checkpoint();
    const targets = new Set(indexes);
    this.#apply({ ...this.#layout, elements: this.#layout.elements.map((element, index) => (targets.has(index) ? { ...element, ...changes } : element)) });
    this.#refresh();
  }

  /** Put the elements in another order. `order` lists their old places. */
  #reorder(order) {
    this.#checkpoint();
    const picked = new Set(this.#picked);
    this.#picked = order.flatMap((old, index) => (picked.has(old) ? [index] : []));
    this.#apply({ ...this.#layout, elements: order.map((old) => this.#layout.elements[old]) });
    this.#refresh();
  }

  /** Move the selection up (+1) or down (-1) in the stack, or all the way with `far`. */
  #restack(direction, far = false) {
    if (!this.#picked.length) return;
    const order = this.#layout.elements.map((_, index) => index);
    const picked = new Set(this.#picked);
    if (far) {
      const rest = order.filter((index) => !picked.has(index));
      const moved = order.filter((index) => picked.has(index));
      this.#reorder(direction > 0 ? [...rest, ...moved] : [...moved, ...rest]);
      return;
    }
    // From the side they move to, so that neighbors do not swap with each other.
    const places = direction > 0 ? order.toReversed() : [...order];
    for (const at of places) {
      const next = at + direction;
      if (picked.has(order[at]) && next >= 0 && next < order.length && !picked.has(order[next])) [order[at], order[next]] = [order[next], order[at]];
    }
    this.#reorder(order);
  }

  /** Line elements up with each other, or a single one with the canvas. */
  #align(side) {
    if (!this.#picked.length) return;
    const chosen = this.#chosen;
    const [left, top, right, bottom] = chosen.length > 1 ? boundsOfAll(chosen) : [0, 0, this.#layout.width, this.#layout.height];
    this.#checkpoint();
    this.#change((element) => {
      const [l, t, r, b] = boundsOf(element);
      const dx = { left: left - l, center: (left + right - l - r) / 2, right: right - r }[side] ?? 0;
      const dy = { top: top - t, middle: (top + bottom - t - b) / 2, bottom: bottom - b }[side] ?? 0;
      return { ...element, x: round(element.x + dx), y: round(element.y + dy) };
    });
    this.#showPanel();
  }

  /** Make the gaps between at least three elements equal. */
  #spread(axis) {
    if (this.#picked.length < 3) return;
    const key = axis ? "y" : "x";
    const boxes = this.#picked.map((index) => ({ index, box: boundsOf(this.#layout.elements[index]) })).sort((a, b) => a.box[axis] - b.box[axis]);
    const filled = boxes.reduce((sum, { box }) => sum + box[axis + 2] - box[axis], 0);
    const [first, last] = [boxes[0].box[axis], Math.max(...boxes.map(({ box }) => box[axis + 2]))];
    const gap = (last - first - filled) / (boxes.length - 1);
    const shift = new Map();
    let at = first;
    for (const { index, box } of boxes) {
      shift.set(index, at - box[axis]);
      at += box[axis + 2] - box[axis] + gap;
    }
    this.#checkpoint();
    this.#change((element, index) => ({ ...element, [key]: round(element[key] + shift.get(index)) }));
    this.#showPanel();
  }

  // Pointer and keyboard

  #toCanvas(event) {
    const box = this.#overlay.getBoundingClientRect();
    return [(event.clientX - box.left) * this.#zoom, (event.clientY - box.top) * this.#zoom];
  }

  /** Everything under this point that can be grabbed, topmost first. */
  #hits([x, y]) {
    const under = ({ x: left, y: top, w, h: height, rotation, locked, hidden }) => {
      const [dx, dy] = rotate(x - left - w / 2, y - top - height / 2, -rotation);
      return !locked && !hidden && Math.abs(dx) <= w / 2 && Math.abs(dy) <= height / 2;
    };
    return this.#layout.elements.flatMap((element, index) => (under(element) ? [index] : [])).reverse();
  }

  #press(event) {
    if (event.button !== 0) return;
    event.preventDefault();
    this.#overlay.focus({ preventScroll: true });
    const edge = event.target.closest(".canvas-handle");
    if (edge) {
      this.#dragCanvas(event, Number(edge.dataset.dx), Number(edge.dataset.dy));
      return;
    }
    const start = this.#toCanvas(event);
    const handle = event.target.closest(".handle");
    let drag;
    let click = () => {};
    if (handle?.classList.contains("handle-rotate")) drag = this.#rotateDrag();
    else if (handle) {
      const [dx, dy] = [Number(handle.dataset.dx), Number(handle.dataset.dy)];
      drag = this.#element ? this.#resizeDrag(dx, dy) : this.#scaleDrag(dx, dy);
    } else {
      const hits = this.#hits(start);
      if (event.shiftKey) {
        if (hits.length) this.#toggle(hits[0]);
        return;
      }
      const at = hits.findIndex((index) => this.#picked.includes(index));
      // Whoever selected something means that, also when it lies below something else. Only a click
      // that did not turn into a drag goes on to the next element underneath.
      if (at === -1) this.#select(...hits.slice(0, 1));
      else if (this.#picked.length > 1 || hits.length > 1) click = () => this.#select(this.#picked.length > 1 ? hits[0] : hits[(at + 1) % hits.length]);
      if (!hits.length) {
        this.#lasso(event, start);
        return;
      }
      drag = this.#moveDrag();
    }
    this.#follow(event, start, drag, click);
  }

  /** Report pointer movements until the button is released. */
  #follow(event, start, drag, click) {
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
    const end = (last) => {
      controller.abort();
      this.#guides.replaceChildren();
      if (moved) {
        this.#showLayers();
        this.#showPanel();
      } else if (last.type === "pointerup") click();
    };
    this.#overlay.addEventListener("pointerup", end, { signal });
    this.#overlay.addEventListener("pointercancel", end, { signal });
  }

  /** Select everything that a frame drawn on the empty canvas touches. */
  #lasso(event, start) {
    const rope = h("div", { class: "lasso" });
    const { width, height } = this.#layout;
    const controller = new AbortController();
    const { signal } = controller;
    let caught = [];
    this.#overlay.setPointerCapture(event.pointerId);
    this.#overlay.addEventListener("pointermove", (move) => {
      const at = this.#toCanvas(move);
      const [left, right] = [start[0], at[0]].sort((a, b) => a - b);
      const [top, bottom] = [start[1], at[1]].sort((a, b) => a - b);
      this.#guides.replaceChildren(rope);
      placeBox(rope, [left, top, right, bottom], width, height);
      caught = this.#layout.elements.flatMap((element, index) => {
        const [l, t, r, b] = boundsOf(element);
        return !element.locked && !element.hidden && l < right && r > left && t < bottom && b > top ? [index] : [];
      });
      this.#picked = caught;
      this.#showOutline();
    }, { signal });
    const end = () => {
      controller.abort();
      this.#guides.replaceChildren();
      if (caught.length) this.#refresh();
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
    this.#apply({ ...before, width, height, elements });
    this.#refresh();
  }

  #moveDrag() {
    const before = new Map(this.#picked.map((index) => [index, this.#layout.elements[index]]));
    const one = before.size === 1 && this.#element;
    // Plain sides for a single element: the box around a rotated one is of no use for lining it up.
    const [left, top, right, bottom] = one ? [one.x, one.y, one.x + one.w, one.y + one.h] : boundsOfAll([...before.values()]);
    return (dx, dy, event) => {
      if (event.shiftKey) [dx, dy] = Math.abs(dx) > Math.abs(dy) ? [dx, 0] : [0, dy];
      const [x, y] = this.#snap(left + dx, top + dy, right - left, bottom - top, event);
      this.#change((_, index) => {
        const element = before.get(index);
        return { ...element, x: round(element.x + x - left), y: round(element.y + y - top) };
      });
      this.#say(`${Math.round(x)}, ${Math.round(y)}`);
    };
  }

  #resizeDrag(sx, sy) {
    const before = this.#element;
    const { x, y, w, h: height, rotation, size, kind } = before;
    return (dx, dy, event) => {
      let [lx, ly] = rotate(dx, dy, -rotation);
      const { grid } = this.#preferences;
      if (grid && !rotation && !event.altKey) {
        const near = (edge, by) => Math.round((edge + by) / grid) * grid - edge;
        lx = near(sx > 0 ? x + w : x, lx);
        ly = near(sy > 0 ? y + height : y, ly);
      }
      let nw = Math.max(4, w + lx * sx);
      let nh = Math.max(4, height + ly * sy);
      const corner = sx !== 0 && sy !== 0;
      if (corner && (event.shiftKey || kind === "text")) {
        const scale = Math.max(nw / w, nh / height);
        [nw, nh] = [w * scale, height * scale];
      }
      // Keep the opposite side where it is, even when the element is rotated.
      const [cx, cy] = rotate(((nw - w) * sx) / 2, ((nh - height) * sy) / 2, rotation);
      const changes = { w: round(nw), h: round(nh), x: round(x + w / 2 + cx - nw / 2), y: round(y + height / 2 + cy - nh / 2) };
      // Corners scale the words along with their box, like in any design tool.
      if (corner && kind === "text") changes.size = Math.max(4, round(size * (nw / w)));
      this.#change((element) => ({ ...element, ...changes }));
      this.#say(`${Math.round(nw)} × ${Math.round(nh)}`);
    };
  }

  /** Scale several elements at once, away from the opposite corner. */
  #scaleDrag(sx, sy) {
    const before = new Map(this.#picked.map((index) => [index, this.#layout.elements[index]]));
    const [left, top, right, bottom] = boundsOfAll([...before.values()]);
    const from = [sx < 0 ? right : left, sy < 0 ? bottom : top];
    return (dx, dy) => {
      const factors = [sx && 1 + (dx * sx) / (right - left), sy && 1 + (dy * sy) / (bottom - top)].filter(Boolean);
      const factor = Math.max(0.05, ...factors);
      this.#change((_, index) => stretch(before.get(index), factor, factor, from));
      this.#say(`${Math.round(factor * 100)} %`);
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
      const rotation = round(((angle + 540) % 360) - 180);
      this.#change((element) => ({ ...element, rotation }));
      this.#say(`${Math.round(rotation)}°`);
    };
  }

  /** Pull a box towards the grid, or its edges and center towards those of the canvas and the others. */
  #snap(x, y, w, height, event) {
    this.#guides.replaceChildren();
    const { snap, grid } = this.#preferences;
    if (event.altKey) return [x, y];
    if (grid) return [Math.round(x / grid) * grid, Math.round(y / grid) * grid];
    if (!snap) return [x, y];
    const others = this.#layout.elements.filter((element, index) => !this.#picked.includes(index) && !element.hidden);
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

  /** A small note below the selection while something is being dragged. */
  #say(text) {
    this.#guides.querySelector(".measure")?.remove();
    const note = h("span", { class: "measure" }, text);
    const [left, , right, bottom] = boundsOfAll(this.#chosen);
    note.style.left = `${((left + right) / 2 / this.#layout.width) * 100}%`;
    note.style.top = `${(bottom / this.#layout.height) * 100}%`;
    this.#guides.append(note);
  }

  #key(event) {
    const command = event.ctrlKey || event.metaKey;
    const key = event.key.toLowerCase();
    const arrows = { arrowleft: [-1, 0], arrowright: [1, 0], arrowup: [0, -1], arrowdown: [0, 1] };
    const commands = {
      z: () => (event.shiftKey ? this.#restore(this.#redo, this.#undo) : this.#restore(this.#undo, this.#redo)),
      y: () => this.#restore(this.#redo, this.#undo),
      d: () => this.#duplicate(),
      c: () => this.#copy(),
      x: () => {
        this.#copy();
        this.#remove();
      },
      v: () => this.#paste(),
      a: () => this.#select(...this.#layout.elements.flatMap((element, index) => (element.locked || element.hidden ? [] : [index]))),
      "+": () => this.#zoomBy(1),
      "=": () => this.#zoomBy(1),
      "-": () => this.#zoomBy(-1),
      0: () => this.#zoomTo(1),
    };
    if (command && commands[key]) commands[key]();
    else if (command) return;
    else if (key === "delete" || key === "backspace") this.#remove();
    else if (key === "escape") {
      if (this.#menu) this.#closeMenu();
      else this.#select();
    } else if (key === "]" || key === "}") this.#restack(1, event.shiftKey);
    else if (key === "[" || key === "{") this.#restack(-1, event.shiftKey);
    else if (arrows[key] && this.#picked.length) {
      const step = event.shiftKey ? 10 : 1;
      if (!event.repeat) this.#checkpoint();
      const [dx, dy] = arrows[key];
      this.#change((element) => ({ ...element, x: round(element.x + dx * step), y: round(element.y + dy * step) }));
      this.#showPanel();
    } else return;
    event.preventDefault();
  }

  // Menu

  #openMenu(event) {
    event.preventDefault();
    const [hit] = this.#hits(this.#toCanvas(event));
    if (hit !== undefined && !this.#picked.includes(hit)) this.#select(hit);
    const some = this.#picked.length > 0;
    const locked = some && this.#chosen.every((element) => element.locked);
    const item = (label, keys, action, enabled = some) => h("button", { type: "button", role: "menuitem", disabled: !enabled, onclick: () => {
      this.#closeMenu();
      action();
      this.#overlay.focus({ preventScroll: true });
    } }, label, keys && h("kbd", {}, keys));
    this.#closeMenu();
    this.#menu = h(
      "div",
      { class: "context-menu", role: "menu" },
      item(t("Copy"), t("Ctrl C"), () => this.#copy()),
      item(t("Paste"), t("Ctrl V"), () => this.#paste(), readStore(CLIPBOARD, []).length > 0),
      item(t("Duplicate"), t("Ctrl D"), () => this.#duplicate()),
      h("hr"),
      item(t("Bring to front"), t("Shift ]"), () => this.#restack(1, true)),
      item(t("Bring forward"), "]", () => this.#restack(1)),
      item(t("Send backward"), "[", () => this.#restack(-1)),
      item(t("Send to back"), t("Shift ["), () => this.#restack(-1, true)),
      h("hr"),
      item(locked ? t("Unlock") : t("Lock"), "", () => this.#set({ locked: !locked })),
      item(t("Hide"), "", () => this.#set({ hidden: true })),
      item(t("Delete"), t("Del"), () => this.#remove()),
    );
    document.body.append(this.#menu);
    const { offsetWidth, offsetHeight } = this.#menu;
    this.#menu.style.left = `${Math.min(event.clientX, innerWidth - offsetWidth - 8)}px`;
    this.#menu.style.top = `${Math.min(event.clientY, innerHeight - offsetHeight - 8)}px`;
  }

  #closeMenu() {
    this.#menu?.remove();
    this.#menu = null;
  }

  // View

  #zoomTo(scale) {
    this.#scale = scale;
    this.#frame.style.setProperty("--zoom", scale);
    this.#showOutline();
    this.#showBar();
  }

  #zoomBy(direction) {
    const at = ZOOMS.findIndex((zoom) => zoom >= this.#scale);
    this.#zoomTo(ZOOMS[Math.min(ZOOMS.length - 1, Math.max(0, at + direction))]);
  }

  #prefer(changes) {
    this.#preferences = { ...this.#preferences, ...changes };
    localStorage.setItem(PREFERENCES, JSON.stringify(this.#preferences));
    this.#showGrid();
    this.#showBar();
  }

  #showGrid() {
    const { grid } = this.#preferences;
    this.#grid.hidden = !grid;
    if (grid) this.#grid.style.backgroundSize = `${(grid / this.#layout.width) * 100}% ${(grid / this.#layout.height) * 100}%`;
  }

  #showOutline() {
    const { width, height } = this.#layout;
    const chosen = this.#chosen;
    this.#outline.hidden = !chosen.length;
    this.#showGrid();
    this.#others.replaceChildren(...(chosen.length > 1 ? chosen.map((element) => {
      const box = h("span", { class: "outline-part" });
      placeBox(box, [element.x, element.y, element.x + element.w, element.y + element.h], width, height);
      box.style.transform = `rotate(${element.rotation}deg)`;
      return box;
    }) : []));
    if (!chosen.length) return;
    const [one] = chosen;
    const box = chosen.length > 1 ? boundsOfAll(chosen) : [one.x, one.y, one.x + one.w, one.y + one.h];
    placeBox(this.#outline, box, width, height);
    this.#outline.classList.toggle("is-group", chosen.length > 1);
    this.#outline.classList.toggle("is-locked", chosen.every((element) => element.locked));
    this.#outline.style.transform = chosen.length > 1 ? "" : `rotate(${one.rotation}deg)`;
  }

  #showBar() {
    const tool = (name, label, action, enabled = true) => h("button", { type: "button", class: "tool", title: label, "aria-label": label, disabled: !enabled, onclick: action }, icon(name));
    const some = this.#picked.length > 0;
    const many = this.#picked.length > 2;
    const { snap, grid } = this.#preferences;
    const snapping = h("select", { "aria-label": t("Snapping") }, [["edges", t("Snap to edges")], ["off", t("No snapping")], ...[5, 10, 20, 50].map((size) => [size, t`Grid of ${size}`])].map(([value, label]) => h("option", { value }, label)));
    snapping.value = grid || (snap ? "edges" : "off");
    snapping.addEventListener("change", () => this.#prefer({ snap: snapping.value !== "off", grid: Number(snapping.value) || 0 }));
    this.#bar.replaceChildren(
      h("div", { class: "tools" }, tool("undo", t("Undo (Ctrl Z)"), () => this.#restore(this.#undo, this.#redo), this.#undo.length > 0), tool("redo", t("Redo (Ctrl Y)"), () => this.#restore(this.#redo, this.#undo), this.#redo.length > 0)),
      h("div", { class: "tools" }, tool("minus", t("Zoom out"), () => this.#zoomBy(-1), this.#scale > ZOOMS[0]), h("button", { type: "button", class: "tool tool-wide", title: t("Fit into the window (Ctrl 0)"), onclick: () => this.#zoomTo(1) }, `${Math.round(this.#scale * 100)} %`), tool("plus", t("Zoom in"), () => this.#zoomBy(1), this.#scale < ZOOMS.at(-1))),
      h("div", { class: "tools" }, [["left", t("Align left")], ["center", t("Align center")], ["right", t("Align right")], ["top", t("Align top")], ["middle", t("Align middle")], ["bottom", t("Align bottom")]].map(([side, label]) => tool(side, label, () => this.#align(side), some))),
      h("div", { class: "tools" }, tool("space-x", t("Same gaps side by side, for three or more"), () => this.#spread(0), many), tool("space-y", t("Same gaps on top of each other, for three or more"), () => this.#spread(1), many)),
      snapping,
    );
  }

  #showLayers() {
    this.#showBar();
    const add = h(
      "details",
      { class: "add-menu" },
      h("summary", { class: "button button-primary" }, t("Add element")),
      h("div", { class: "menu" }, ADDABLE.map(([group, items]) => [
        h("h3", {}, group),
        items.map(([label, template]) => h("button", { type: "button", onclick: () => this.#add(template) }, icon(template.kind ?? "text"), label)),
      ])),
    );
    // Topmost first, the way they are stacked on the canvas.
    const rows = this.#layout.elements.map((element, index) => this.#layerRow(element, index)).reverse();
    this.#layers.replaceChildren(
      add,
      h("h2", {}, t("Elements")),
      rows.length ? h("ul", { class: "layer-list" }, rows) : h("p", { class: "hint" }, t("Nothing here yet. Add something.")),
      h("button", { type: "button", class: "button button-small", "aria-pressed": String(!this.#picked.length), onclick: () => this.#select() }, t("Size and background")),
    );
  }

  #layerRow(element, index) {
    const small = (name, label, action, pressed) => h("button", { type: "button", class: "layer-tool", title: label, "aria-label": `${label}: ${nameOf(element)}`, "aria-pressed": String(pressed), onclick: action }, icon(name));
    const row = h(
      "li",
      { draggable: true, class: `${this.#picked.includes(index) ? "is-picked" : ""} ${element.hidden ? "is-hidden-layer" : ""}` },
      h("button", {
        type: "button",
        class: "layer-name",
        title: t`${KINDS[element.kind]}. Shift-click to select several, drag to change the order.`,
        "aria-pressed": String(this.#picked.includes(index)),
        onclick: (event) => {
          if (event.shiftKey || event.ctrlKey || event.metaKey) this.#toggle(index);
          else this.#select(index);
          this.#overlay.focus({ preventScroll: true });
        },
      }, icon(element.kind), h("span", {}, nameOf(element))),
      small(element.locked ? "lock" : "unlock", element.locked ? t("Unlock") : t("Lock"), () => this.#set({ locked: !element.locked }, [index]), element.locked),
      small(element.hidden ? "eye-off" : "eye", element.hidden ? t("Show") : t("Hide"), () => this.#set({ hidden: !element.hidden }, [index]), element.hidden),
    );
    row.addEventListener("dragstart", (event) => {
      event.dataTransfer.setData("text/x-layer", String(index));
      event.dataTransfer.effectAllowed = "move";
    });
    const isAbove = (event) => event.offsetY < row.offsetHeight / 2;
    row.addEventListener("dragover", (event) => {
      if (!event.dataTransfer.types.includes("text/x-layer")) return;
      event.preventDefault();
      row.classList.toggle("drop-above", isAbove(event));
      row.classList.toggle("drop-below", !isAbove(event));
    });
    row.addEventListener("dragleave", () => row.classList.remove("drop-above", "drop-below"));
    row.addEventListener("drop", (event) => {
      event.preventDefault();
      const from = Number(event.dataTransfer.getData("text/x-layer"));
      if (Number.isNaN(from) || from === index) return this.#showLayers();
      const order = this.#layout.elements.map((_, old) => old).filter((old) => old !== from);
      // The list runs from top to bottom, the elements from bottom to top.
      order.splice(order.indexOf(index) + (isAbove(event) ? 1 : 0), 0, from);
      this.#reorder(order);
    });
    return row;
  }

  // Panel

  #showPanel() {
    const content = this.#element ? this.#onePanel() : this.#picked.length ? this.#groupPanel() : this.#canvasPanel();
    this.#panel.replaceChildren(...content);
  }

  #onePanel() {
    const [index] = this.#picked;
    return elementPanel({
      read: () => this.#layout.elements[index],
      write: (changes) => this.#change((element) => ({ ...element, ...changes })),
      begin: () => {
        this.#checkpoint();
        this.#showBar();
      },
      done: () => this.#showLayers(),
      redraw: () => {
        this.#showLayers();
        this.#showPanel();
      },
      isCurrent: () => this.#picked.length === 1 && this.#picked[0] === index,
      onTry: this.#onTry,
    });
  }

  #groupPanel() {
    const button = (label, action) => h("button", { type: "button", class: "button button-small", onclick: action }, label);
    const color = h("input", { type: "color", value: this.#chosen[0].color });
    color.addEventListener("change", () => this.#set({ color: color.value }));
    const opacity = h("input", { type: "range", min: 0, max: 100, value: this.#chosen[0].opacity });
    opacity.addEventListener("change", () => this.#set({ opacity: Number(opacity.value) }));
    return [
      h("h2", {}, t`${this.#picked.length} elements`),
      h("p", { class: "hint" }, t("Drag to move them together, or a corner to scale them. The buttons above the canvas line them up.")),
      field(t("Color of all"), color),
      field(t("Opacity of all"), opacity),
      h("div", { class: "row" }, button(t("Duplicate"), () => this.#duplicate()), button(t("Copy"), () => this.#copy()), button(t("Delete"), () => this.#remove())),
    ];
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
      h("h2", {}, t("Background")),
      backgroundFields({
        background: this.#layout.background,
        begin: () => {
          this.#checkpoint();
          this.#showBar();
        },
        onChange: (background) => this.#apply({ ...this.#layout, background }),
      }),
      h("h2", {}, t("Widget size")),
      h("div", { class: "pair-fields" }, field(t("Width"), side("width")), field(t("Height"), side("height"))),
      field(t("Resize the elements too"), along),
      h(
        "details",
        { class: "more" },
        h("summary", {}, t("Mouse and keyboard")),
        h("dl", { class: "shortcuts" }, [
          [t("Shift + click"), t("Select several")],
          [t("Drag on empty space"), t("Select with a frame")],
          [t("Click again"), t("Go to the element below")],
          [t("Shift + drag"), t("Move straight, or keep the shape at a corner")],
          [t("Alt + drag"), t("No snapping")],
          [t("Arrows"), t("Move by 1, with Shift by 10")],
          [t("Ctrl C, X, V, D"), t("Copy, cut, paste, duplicate")],
          [t("Ctrl + wheel"), t("Zoom")],
          ["[ and ]", t("Send back, bring forward")],
        ].map(([keys, text]) => h("div", {}, h("dt", {}, keys), h("dd", {}, text)))),
      ),
    ];
  }
}

/** Place something by its [left, top, right, bottom] on the canvas. */
function placeBox(node, [left, top, right, bottom], width, height) {
  Object.assign(node.style, {
    left: `${(left / width) * 100}%`,
    top: `${(top / height) * 100}%`,
    width: `${((right - left) / width) * 100}%`,
    height: `${((bottom - top) / height) * 100}%`,
  });
}
