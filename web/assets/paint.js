/** Shapes, colors and gradients for widgets. Rust twin: plugins/opendeck/src/paint.rs. */

const SVG = "http://www.w3.org/2000/svg";
/** Outlines in a box of 100 by 100. Every number in them is part of a pair of absolute coordinates. */
export const SHAPES = await (await fetch("/assets/shapes.json")).json();

let ids = 0;
/** Several widgets can be on one page, so their gradients must not share names. */
export const newId = (kind) => `hrm-${kind}-${++ids}`;

export function svg(tag, attributes = {}, ...children) {
  const element = document.createElementNS(SVG, tag);
  for (const [key, value] of Object.entries(attributes)) element.setAttribute(key, value);
  element.append(...children);
  return element;
}

/** Outline of a shape, stretched to a size. */
export function shapePath(shape, w, height, radius = 0) {
  if (shape === "rectangle") {
    const r = Math.min(radius, w / 2, height / 2);
    if (!r) return `M0 0H${w}V${height}H0Z`;
    return `M${r} 0H${w - r}A${r} ${r} 0 0 1 ${w} ${r}V${height - r}A${r} ${r} 0 0 1 ${w - r} ${height}H${r}A${r} ${r} 0 0 1 0 ${height - r}V${r}A${r} ${r} 0 0 1 ${r} 0Z`;
  }
  let across = false;
  return SHAPES[shape].replace(/[\d.]+/g, (number) => {
    across = !across;
    return ((Number(number) * (across ? w : height)) / 100).toFixed(2);
  });
}

function linearEnds(w, height, angle) {
  const [dx, dy] = [Math.sin((angle * Math.PI) / 180), -Math.cos((angle * Math.PI) / 180)];
  const half = (Math.abs(w * dx) + Math.abs(height * dy)) / 2;
  return { x1: w / 2 - dx * half, y1: height / 2 - dy * half, x2: w / 2 + dx * half, y2: height / 2 + dy * half };
}

/** A gradient definition with a function that recolors and turns it. */
function gradientNode(kind, w, height) {
  const id = newId("paint");
  const node = kind === "radial"
    ? svg("radialGradient", { id, gradientUnits: "userSpaceOnUse", cx: w / 2, cy: height / 2, r: Math.hypot(w, height) / 2 })
    : svg("linearGradient", { id, gradientUnits: "userSpaceOnUse" });
  let painted = "";
  const update = (colors, angle) => {
    if (kind === "linear") for (const [key, value] of Object.entries(linearEnds(w, height, angle))) node.setAttribute(key, value);
    if (painted === colors.join()) return;
    painted = colors.join();
    node.replaceChildren(...colors.map((color, index) =>
      svg("stop", { offset: colors.length > 1 ? index / (colors.length - 1) : 0, "stop-color": color })));
  };
  return { node, update, fill: `url(#${id})` };
}

/**
 * How to color an element. Returns a function from the plain color to what goes into `fill`; the zone
 * takes the place of the first color of a gradient.
 */
export function elementPaint(element, group) {
  const { gradient, w, h: height } = element;
  if (gradient.kind === "none") return (color) => color;
  const { node, update, fill } = gradientNode(gradient.kind, w, height);
  group.append(node);
  return (color, inZone) => {
    update(inZone ? [color, ...gradient.colors.slice(1)] : gradient.colors, gradient.angle);
    return fill;
  };
}

/** Draw what lies behind all elements. Returns nothing when there is nothing to draw. */
export function drawBackground(layout, root, animate) {
  const { background, width, height } = layout;
  const { kind, border } = background;
  if (kind === "none" && !border) return undefined;
  const radius = (Math.min(width, height) * background.radius) / 100;
  const outline = shapePath("rectangle", width, height, radius);
  const group = svg("g", { class: "background", opacity: background.opacity / 100 });
  const turning = animate && background.turn_s > 0 && (kind === "linear" || kind === "conic");
  let update = () => {};

  if (kind === "solid") {
    const area = svg("path", { d: outline });
    group.append(area);
    update = ([first]) => area.setAttribute("fill", first);
  } else if (kind === "linear" || kind === "radial") {
    const gradient = gradientNode(kind, width, height);
    group.append(gradient.node, svg("path", { d: outline, fill: gradient.fill }));
    update = (colors, turned) => gradient.update(colors, background.angle + turned);
  } else if (kind === "conic") {
    // SVG knows no color wheels, but CSS does.
    const wheel = document.createElement("div");
    Object.assign(wheel.style, { height: "100%", borderRadius: `${radius}px` });
    const room = svg("foreignObject", { width, height });
    room.append(wheel);
    group.append(room);
    update = (colors, turned) => {
      wheel.style.background = `conic-gradient(from ${background.angle + turned}deg, ${[...colors, colors[0]].join(", ")})`;
    };
  } else if (kind === "picture") {
    const id = newId("clip");
    group.append(svg("clipPath", { id }, svg("path", { d: outline })));
    if (background.url) {
      group.append(svg("image", { width, height, href: background.url, preserveAspectRatio: "xMidYMid slice", "clip-path": `url(#${id})` }));
    }
  }
  if (border) {
    const inner = shapePath("rectangle", Math.max(1, width - border), Math.max(1, height - border), Math.max(0, radius - border / 2));
    group.append(svg("path", { d: inner, transform: `translate(${border / 2} ${border / 2})`, fill: "none", stroke: background.border_color, "stroke-width": border }));
  }
  root.append(group);
  return {
    moving: turning,
    update({ values, now }) {
      const zone = background.zone_color && values?.zone_color;
      const colors = zone ? [zone, ...background.colors.slice(1)] : background.colors;
      update(colors, turning ? ((now / 1000 / background.turn_s) * 360) % 360 : 0);
    },
  };
}
