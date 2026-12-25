import { svg } from "./paint.js";

/** Drawn with a pen of 1.6 on a 20 by 20 sheet. */
const PATHS = {
  undo: "M4 8h8a4 4 0 0 1 0 8H8M4 8l4-4M4 8l4 4",
  redo: "M16 8H8a4 4 0 0 0 0 8h4M16 8l-4-4M16 8l-4 4",
  eye: "M2 10s3-5 8-5 8 5 8 5-3 5-8 5-8-5-8-5ZM10 7.8a2.2 2.2 0 1 0 0 4.4 2.2 2.2 0 0 0 0-4.4Z",
  "eye-off": "M4 4l12 12M8 5.3A8 8 0 0 1 10 5c5 0 8 5 8 5a14 14 0 0 1-2.4 2.8M12 14.7a8 8 0 0 1-2 .3c-5 0-8-5-8-5a14 14 0 0 1 3.2-3.4",
  lock: "M5 9h10v8H5ZM7 9V6.5a3 3 0 0 1 6 0V9",
  unlock: "M5 9h10v8H5ZM7 9V6a3 3 0 0 1 5.8-1",
  minus: "M5 10h10",
  plus: "M5 10h10M10 5v10",
  left: "M3 3v14M6 6h11v3H6ZM6 12h7v3H6Z",
  center: "M10 3v14M4 6h12v3H4ZM6 12h8v3H6Z",
  right: "M17 3v14M3 6h11v3H3ZM7 12h7v3H7Z",
  top: "M3 3h14M6 6v11h3V6ZM12 6v7h3V6Z",
  middle: "M3 10h14M6 4v12h3V4ZM12 6v8h3V6Z",
  bottom: "M3 17h14M6 3v11h3V3ZM12 7v7h3V7Z",
  "space-x": "M3 3v14M17 3v14M8 6h4v8H8Z",
  "space-y": "M3 3h14M3 17h14M6 8v4h8V8Z",
  text: "M4 5h12M10 5v11",
  heart: "M10 16C5 12 3 9.500 3 7a3.600 3.600 0 0 1 7-1.200A3.600 3.600 0 0 1 17 7c0 2.500-2 5-7 9Z",
  trace: "M2 11h4l2-6 3 11 2-5h5",
  ring: "M5 15a7 7 0 1 1 10 0",
  speedo: "M4 14a7 7 0 1 1 12 0M10 11l4-4",
  bar: "M3 8h14v4H3ZM3 8h8v4H3Z",
  zones: "M2 8h2.500v4H2ZM6 8h2.500v4H6ZM10 8h2.500v4H10ZM14 8h3v4h-3Z",
  box: "M4 4h12v12H4Z",
  image: "M3 4h14v12H3ZM3 13l4-4 4 4 2-2 4 4M13 7.500h.01",
  ripple: "M10 8.500a1.500 1.500 0 1 0 0 3 1.500 1.500 0 0 0 0-3ZM10 5a5 5 0 1 0 0 10 5 5 0 0 0 0-10ZM10 2a8 8 0 1 0 0 16 8 8 0 0 0 0-16Z",
  particles: "M6 13h.01M10 9h.01M14 12h.01M7 6h.01M13 5h.01M10 16h.01",
};

export function icon(name) {
  const path = svg("path", { d: PATHS[name], fill: "none", stroke: "currentColor", "stroke-width": 1.6, "stroke-linecap": "round", "stroke-linejoin": "round" });
  return svg("svg", { viewBox: "0 0 20 20", class: "icon", "aria-hidden": "true" }, path);
}
