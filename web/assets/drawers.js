/**
 * One drawer per kind of element. Each builds its nodes once and returns a function that brings them up
 * to date, with `moving` set on it if that is needed between readings as well.
 * Rust twin: plugins/opendeck/src/render.rs.
 */

import { shapePath, svg, newId } from "./paint.js";

const TRACE_GAP_MS = 120_000;
const TURN = 2 * Math.PI;

export const clamp = (value, low, high) => Math.min(high, Math.max(low, value));

/** Effort zone of a heart rate, from 1 to 5. */
export function zoneOf(bpm, { max_hr: max, limits }) {
  return 1 + limits.filter((limit) => (bpm / max) * 100 >= limit).length;
}

/** The same "random" numbers here and on the keys. */
function chance(seed, salt) {
  const value = Math.sin(seed * 127.1 + salt * 311.7) * 43758.5453;
  return value - Math.floor(value);
}

export const isHeartRate = (metric) => !["hrv", "battery"].includes(metric);

/** Where a gauge ends. */
export const endOf = (element, zones) => element.max || (isHeartRate(element.metric) ? zones.max_hr : 100);

export function fillText(template, values) {
  return template.replace(/\{(bpm|min|avg|max|zone|zone_name|percent|hrv|battery)\}/g, (_, key) => values?.[key] ?? "--");
}

function fontOf(element) {
  return `${element.weight} ${element.size}px "${element.font}", Archivo, sans-serif`;
}

function outlined(node, element) {
  if (element.outline <= 0) return;
  node.setAttribute("stroke", element.outline_color);
  // Half of it hides behind the letters.
  node.setAttribute("stroke-width", element.outline * 2);
  node.setAttribute("stroke-linejoin", "round");
  node.setAttribute("paint-order", "stroke");
}

/** Digits on wheels, like in an old counter. */
function rollingText(element, group) {
  const { w, h: height, size, align } = element;
  const box = document.createElement("div");
  box.className = `rolling rolling-${align}`;
  Object.assign(box.style, { height: `${height}px`, font: fontOf(element), lineHeight: "1", fontStretch: `${element.stretch}%`, letterSpacing: `${element.spacing}px` });
  if (element.outline > 0) {
    box.style.webkitTextStroke = `${element.outline * 2}px ${element.outline_color}`;
    box.style.paintOrder = "stroke";
  }
  const room = svg("foreignObject", { width: w, height, overflow: "visible" });
  room.append(box);
  group.append(room);
  let shape = "";
  return ({ values, color }) => {
    box.style.color = color;
    const text = fillText(element.text, values);
    // Counted from the right, so that the ones stay the ones when a number gets longer.
    const next = text.replace(/\d/g, "0");
    if (next !== shape) {
      shape = next;
      box.replaceChildren(...[...text].map((char) => {
        const cell = document.createElement("span");
        if (/\d/.test(char)) {
          cell.className = "wheel";
          const strip = document.createElement("span");
          strip.textContent = [..."0123456789"].join("\n");
          cell.append(strip);
        } else cell.textContent = char;
        return cell;
      }));
    }
    [...text].forEach((char, index) => {
      const strip = box.children[index].firstElementChild;
      // Not a transform: Chromium forgets to clip those in here while they are moving.
      if (strip) strip.style.marginTop = `${-Number(char)}em`;
    });
  };
}

/** Fill a shape up to a level, with a surface that sloshes a little. */
function filling(element, group, nodes) {
  const { w, h: height } = element;
  const id = newId("level");
  const level = svg("path");
  group.append(svg("clipPath", { id }, level));
  const [rest, full] = nodes;
  rest.setAttribute("opacity", element.track / 100);
  const inside = svg("g", { "clip-path": `url(#${id})` }, full);
  group.append(rest, inside);
  let shown = null;
  return ({ fraction, now, still }) => {
    // Rises and falls slowly, whatever the readings do.
    shown = shown === null || still ? fraction : shown + (fraction - shown) * 0.08;
    const top = height * (1 - shown);
    const swing = still || shown <= 0 || shown >= 1 ? 0 : height * 0.025;
    const surface = Array.from({ length: 17 }, (_, index) => {
      const x = (index / 16) * w;
      return `L${x.toFixed(1)} ${(top + Math.sin((index / 16) * TURN * 1.4 + now / 500) * swing).toFixed(1)}`;
    }).join("");
    level.setAttribute("d", `M0 ${height}${surface}L${w} ${height}Z`);
  };
}

function solid(element, group, path) {
  const shape = () => svg("path", { d: path });
  if (!element.filling) {
    const node = shape();
    outlined(node, element);
    group.append(node);
    return ({ fill }) => node.setAttribute("fill", fill);
  }
  const nodes = [shape(), shape()];
  const pour = filling(element, group, nodes);
  if (element.outline > 0) {
    group.append(svg("path", { d: path, fill: "none", stroke: element.outline_color, "stroke-width": element.outline * 2, "stroke-linejoin": "round" }));
  }
  const draw = (state) => {
    for (const node of nodes) node.setAttribute("fill", state.fill);
    pour(state);
  };
  draw.moving = true;
  return draw;
}

/** Part of a circle that is open at the bottom, as a circle with a single dash. */
function arcOf({ w, h: height, stroke, sweep }) {
  const r = Math.max(1, (Math.min(w, height) - stroke) / 2);
  const round = TURN * r;
  const start = 90 + (360 - sweep) / 2;
  const node = (from, to, cap) => svg("circle", {
    cx: w / 2,
    cy: height / 2,
    r,
    fill: "none",
    "stroke-width": stroke,
    "stroke-linecap": cap,
    "stroke-dasharray": `${(round * (to - from) * sweep) / 360} ${round}`,
    transform: `rotate(${start + from * sweep} ${w / 2} ${height / 2})`,
  });
  return { r, start, node, dash: (part) => `${(round * part * sweep) / 360} ${round}` };
}

/** The arc of rings and speedometers, with the part up to the current value lit. */
function gauge(element, group) {
  const { node, dash } = arcOf(element);
  const cap = element.sweep === 360 ? "butt" : "round";
  const track = node(0, 1, cap);
  track.setAttribute("opacity", element.track / 100);
  const arc = node(0, 0, "round");
  arc.style.transition = "stroke-dasharray 0.5s, stroke 0.5s";
  group.append(track, arc);
  return ({ fill, fraction }) => {
    track.setAttribute("stroke", fill);
    arc.setAttribute("stroke", fill);
    arc.setAttribute("stroke-dasharray", dash(fraction));
    // A round cap would leave a dot behind on an empty gauge.
    arc.setAttribute("visibility", fraction > 0 ? "visible" : "hidden");
  };
}

export const drawers = {
  text(element, group) {
    if (element.rolling) return rollingText(element, group);
    const { w, h: height, size } = element;
    const anchor = { left: "start", center: "middle", right: "end" }[element.align];
    const x = { left: 0, center: w / 2, right: w }[element.align];
    const node = svg("text", {
      x,
      // Half the cap height of Archivo below the middle puts digits in the optical center.
      y: height / 2 + size * 0.343,
      "text-anchor": anchor,
    });
    node.style.font = fontOf(element);
    node.style.fontStretch = `${element.stretch}%`;
    node.style.fontVariantNumeric = "tabular-nums lining-nums";
    node.style.letterSpacing = `${element.spacing}px`;
    outlined(node, element);
    group.append(node);
    return ({ values, fill }) => {
      node.textContent = fillText(element.text, values);
      node.setAttribute("fill", fill);
    };
  },

  heart(element, group) {
    if (!element.url) return solid(element, group, shapePath("heart", element.w, element.h));
    if (!element.filling) return drawers.image(element, group);
    const picture = () => svg("image", { width: element.w, height: element.h, href: element.url });
    const draw = filling(element, group, [picture(), picture()]);
    draw.moving = true;
    return draw;
  },

  box(element, group) {
    return solid(element, group, shapePath(element.shape, element.w, element.h, element.radius));
  },

  image(element, group) {
    if (!element.url) return () => {};
    const node = svg("image", { width: element.w, height: element.h, href: element.url });
    if (element.radius > 0) node.style.clipPath = `inset(0 round ${element.radius}px)`;
    group.append(node);
    return () => {};
  },

  ring: gauge,

  speedo(element, group, zones) {
    const { w, h: height, stroke, sweep, size } = element;
    const { r, start, node } = arcOf(element);
    const { min } = element;
    const max = endOf(element, zones);
    const byZone = element.zone_color && isHeartRate(element.metric);
    const partOf = (value) => clamp((value - min) / Math.max(1, max - min), 0, 1);
    const place = (part, distance) => {
      const angle = ((start + part * sweep) * Math.PI) / 180;
      return [w / 2 + Math.cos(angle) * distance, height / 2 + Math.sin(angle) * distance];
    };

    const edges = [0, ...zones.limits.map((limit) => partOf((limit / 100) * zones.max_hr)), 1];
    const arcs = byZone ? zones.colors.map((color, index) => {
      const arc = node(edges[index], edges[index + 1], "butt");
      arc.setAttribute("stroke", color);
      return arc;
    }) : [];
    const lit = byZone ? () => {} : gauge(element, group);
    group.append(...arcs);

    const marks = svg("path", { fill: "none", "stroke-width": Math.max(1, stroke / 8), opacity: 0.7 });
    marks.setAttribute("d", Array.from({ length: 21 }, (_, index) => {
      const near = r - stroke * 0.75;
      const [x1, y1] = place(index / 20, near);
      const [x2, y2] = place(index / 20, near - stroke * (index % 4 ? 0.25 : 0.55));
      return `M${x1.toFixed(1)} ${y1.toFixed(1)}L${x2.toFixed(1)} ${y2.toFixed(1)}`;
    }).join(""));
    const numbers = element.labels ? Array.from({ length: 6 }, (_, index) => {
      const [x, y] = place(index / 5, r - stroke * 1.45 - size * 0.8);
      const number = svg("text", { x, y: y + size * 0.343, "text-anchor": "middle", opacity: 0.85 });
      number.style.font = `600 ${size}px "${element.font}", Archivo, sans-serif`;
      number.textContent = Math.round(min + ((max - min) * index) / 5);
      return number;
    }) : [];

    const long = r - stroke * 1.1;
    const wide = Math.max(1, stroke * 0.28);
    const needle = svg("path", { d: `M${-long * 0.16} ${-wide}L${long} 0L${-long * 0.16} ${wide}Z` });
    needle.style.transition = "transform 0.6s cubic-bezier(0.3, 1.4, 0.6, 1)";
    const hub = svg("circle", { cx: w / 2, cy: height / 2, r: wide * 2.2 });
    group.append(marks, ...numbers, needle, hub);
    return (state) => {
      const { fraction, values, plain } = state;
      lit(state);
      arcs.forEach((arc, index) => arc.setAttribute("opacity", values?.zone === index + 1 ? 1 : 0.4));
      marks.setAttribute("stroke", plain);
      for (const part of [needle, hub, ...numbers]) part.setAttribute("fill", plain);
      needle.style.transform = `translate(${w / 2}px, ${height / 2}px) rotate(${start + fraction * sweep}deg)`;
    };
  },

  bar(element, group, zones) {
    const { w, h: height, segments } = element;
    const upright = height > w;
    if (segments > 0) {
      const long = upright ? height : w;
      const gap = Math.min(6, long / (segments * 4));
      const length = (long - gap * (segments - 1)) / segments;
      const max = endOf(element, zones);
      const lamps = Array.from({ length: segments }, (_, index) => {
        const at = index * (length + gap);
        const [lw, lh] = upright ? [w, length] : [length, height];
        return svg("rect", { x: upright ? 0 : at, y: upright ? height - at - length : 0, width: lw, height: lh, rx: Math.min(element.radius, lw / 2, lh / 2) });
      });
      group.append(...lamps);
      return ({ fill, fraction }) => {
        const lit = Math.ceil(fraction * segments);
        lamps.forEach((lamp, index) => {
          // Every lamp has the color of the zone it stands for, like the meter on a mixing desk.
          const value = element.min + ((max - element.min) * (index + 0.5)) / segments;
          const own = element.zone_color && isHeartRate(element.metric) && zones.colors[zoneOf(value, zones) - 1];
          lamp.setAttribute("fill", own || fill);
          lamp.setAttribute("opacity", index < lit ? 1 : element.track / 100);
        });
      };
    }
    const rx = Math.min(element.radius, w / 2, height / 2);
    const track = svg("rect", { width: w, height, rx, opacity: element.track / 100 });
    const bar = svg("rect", { width: w, height, rx });
    group.append(track, bar);
    return ({ fill, fraction }) => {
      track.setAttribute("fill", fill);
      bar.setAttribute("fill", fill);
      bar.setAttribute("width", upright ? w : w * fraction);
      bar.setAttribute("height", upright ? height * fraction : height);
      bar.setAttribute("y", upright ? height * (1 - fraction) : 0);
    };
  },

  zones(element, group, zones) {
    const { w, h: height } = element;
    const gap = Math.min(6, w / 40);
    const width = (w - gap * 4) / 5;
    const segments = zones.colors.map((color, index) => {
      const rx = Math.min(element.radius, width / 2, height / 2);
      return svg("rect", { x: index * (width + gap), width, height, rx, fill: color });
    });
    group.append(...segments);
    return ({ values }) => {
      segments.forEach((segment, index) => {
        segment.setAttribute("opacity", values?.zone === index + 1 ? 1 : 0.28);
      });
    };
  },

  trace(element, group, zones) {
    const { w, h: height, stroke, chart } = element;
    const labels = element.labels && chart !== "ecg";
    const left = labels ? element.size * 2 : 0;
    const box = { left, width: Math.max(1, w - left), height, margin: stroke * 1.3 };

    if (element.grid) group.append(svg("path", { d: gridPath(box), class: "ink-stroke", fill: "none", opacity: 0.25, "stroke-width": Math.max(1, stroke / 4) }));
    const numbers = labels ? ["high", "low"].map((key) => {
      const node = svg("text", {
        x: left - element.size * 0.4,
        y: key === "high" ? element.size * 0.75 : height - element.size * 0.05,
        "text-anchor": "end",
        opacity: 0.8,
      });
      node.style.font = `600 ${element.size}px "${element.font}", Archivo, sans-serif`;
      node.style.fontVariantNumeric = "tabular-nums lining-nums";
      return node;
    }) : [];
    const area = svg("path", { opacity: 0.25 });
    const line = svg("path", { fill: "none", "stroke-width": stroke, "stroke-linecap": "round", "stroke-linejoin": "round" });
    const bars = svg("g");
    const pen = svg("circle", { r: box.margin });
    group.append(...numbers, area, line, bars, pen);

    const draw = ({ values, fill: color, points, now }) => {
      for (const node of group.querySelectorAll(".ink-stroke")) node.setAttribute("stroke", color);
      for (const node of [...numbers, area, pen]) node.setAttribute("fill", color);
      line.setAttribute("stroke", color);

      const span = element.seconds * 1000;
      const visible = points.filter((point) => now - point.ts <= span);
      const [low, high] = rangeOf(element, visible, zones);
      const y = (bpm) => clamp(box.margin + (1 - (bpm - low) / (high - low)) * (height - 2 * box.margin), box.margin, height - box.margin);
      const x = (ts) => left + box.margin + (1 - (now - ts) / span) * (box.width - 2 * box.margin);
      if (labels) [high, low].forEach((bpm, index) => { numbers[index].textContent = visible.length ? Math.round(bpm) : ""; });

      let runs = [];
      if (chart === "bars") {
        bars.replaceChildren(...barsOf(visible, now, span, box, stroke).map(({ left: at, width, bpm }) => {
          const top = Math.min(y(bpm), height - 2);
          const fill = element.zone_color && values ? zones.colors[zoneOf(bpm, zones) - 1] : color;
          return svg("rect", { x: at, y: top, width, height: height - top, rx: Math.min(element.radius, width / 2), fill });
        }));
      } else if (chart === "ecg") {
        const middle = height * 0.7;
        const tall = height * 0.7 - box.margin;
        runs = [ecgOf(points, now, span).map(([ts, volt]) => [x(ts), middle - volt * tall])];
      } else {
        runs = runsOf(visible).map((run) => run.map((point) => [x(point.ts), y(point.bpm)]));
      }
      const path = (run) => run.map(([px, py], index) => `${index ? "L" : "M"}${px.toFixed(1)} ${py.toFixed(1)}`).join("");
      line.setAttribute("d", runs.map(path).join(""));
      area.setAttribute("d", chart === "area"
        ? runs.map((run) => `${path(run)}L${run.at(-1)[0].toFixed(1)} ${height}L${run[0][0].toFixed(1)} ${height}Z`).join("")
        : "");
      const end = runs.at(-1)?.at(-1);
      pen.setAttribute("visibility", end ? "visible" : "hidden");
      if (end) {
        pen.setAttribute("cx", end[0]);
        pen.setAttribute("cy", end[1]);
      }
    };
    draw.moving = true;
    return draw;
  },

  ripple(element, group) {
    const { w, h: height, stroke, count } = element;
    const most = Math.max(1, (Math.min(w, height) - stroke) / 2);
    const rings = Array.from({ length: count }, () => svg("circle", { cx: w / 2, cy: height / 2, fill: "none" }));
    group.append(...rings);
    const draw = ({ values, fill, beats }) => {
      rings.forEach((ring, index) => {
        const age = ((beats % 1) + index) / count;
        ring.setAttribute("stroke", fill);
        ring.setAttribute("r", most * (0.3 + 0.7 * age));
        ring.setAttribute("stroke-width", stroke * (1 - age * 0.7));
        ring.setAttribute("opacity", values ? 1 - age : 0);
      });
    };
    draw.moving = true;
    return draw;
  },

  particles(element, group) {
    const { w, h: height, size, count } = element;
    const shape = element.shape === "rectangle" ? shapePath("rectangle", size, size, element.radius) : shapePath(element.shape, size, size);
    const all = Array.from({ length: count }, () => svg("path", { d: shape }));
    group.append(...all);
    const [dx, dy] = [Math.sin((element.direction * Math.PI) / 180), -Math.cos((element.direction * Math.PI) / 180)];
    const along = Math.abs(w * dx) + Math.abs(height * dy);
    const across = Math.abs(w * dy) + Math.abs(height * dx);
    const life = 600 / element.speed;
    const draw = ({ values, fill, beats }) => {
      all.forEach((particle, index) => {
        const time = beats / life + (index + chance(index, 1)) / count;
        const seed = index + Math.floor(time) * 61;
        const age = time % 1;
        const [side, large, turn] = [2, 3, 4].map((salt) => chance(seed, salt));
        const forward = (age - 0.5) * along;
        const aside = (side - 0.5) * across * 0.9 + Math.sin((age * 2 + turn) * TURN) * across * 0.03;
        const x = w / 2 + dx * forward - dy * aside;
        const y = height / 2 + dy * forward + dx * aside;
        particle.setAttribute("transform", `translate(${x.toFixed(1)} ${y.toFixed(1)}) rotate(${((turn - 0.5) * 50).toFixed(1)}) scale(${(0.5 + large * 0.6).toFixed(2)}) translate(${-size / 2} ${-size / 2})`);
        particle.setAttribute("fill", fill);
        particle.setAttribute("opacity", values ? clamp(Math.min(age * 6, (1 - age) * 3), 0, 1).toFixed(2) : 0);
      });
    };
    draw.moving = true;
    return draw;
  },
};

function gridPath({ left, width, height }) {
  const across = [0, 1, 2, 3, 4].map((row) => `M${left} ${(height * row) / 4}h${width}`);
  const down = [0, 1, 2, 3, 4, 5, 6].map((column) => `M${left + (width * column) / 6} 0v${height}`);
  return [...across, ...down].join("");
}

/** Lowest and highest heart rate a chart has room for. */
function rangeOf(element, points, zones) {
  if (element.fixed_range) return [element.min, Math.max(element.min + 1, element.max || zones.max_hr)];
  if (!points.length) return [0, 1];
  const low = Math.min(...points.map((point) => point.bpm));
  const high = Math.max(...points.map((point) => point.bpm));
  // Do not blow up a resting heart's tiny variations into a mountain range.
  const spare = Math.max(0, 24 - (high - low)) / 2;
  return [low - spare, high + spare];
}

/** Split readings where nothing was measured for a while. */
function runsOf(points) {
  const runs = [];
  points.forEach((point, index) => {
    if (index && point.ts - points[index - 1].ts <= TRACE_GAP_MS) runs.at(-1).push(point);
    else runs.push([point]);
  });
  return runs;
}

/** Average readings per bar. Bars belong to fixed stretches of time, so they step instead of wobble. */
function barsOf(points, now, span, { left, width }, thickness) {
  const wide = Math.max(1, thickness);
  const slot = wide * 1.5;
  const count = Math.max(1, Math.floor(width / slot));
  const length = span / count;
  const latest = Math.floor(now / length);
  const buckets = new Map();
  for (const { ts, bpm } of points) {
    const bucket = latest - Math.floor(ts / length);
    if (bucket >= count) continue;
    const sums = buckets.get(bucket) ?? [0, 0];
    buckets.set(bucket, [sums[0] + bpm, sums[1] + 1]);
  }
  return [...buckets].map(([bucket, [sum, readings]]) => ({ left: left + width - bucket * slot - wide, width: wide, bpm: sum / readings }));
}

/** One heartbeat as [part of the beat, height]. For looks only, not taken from a real ECG. */
const ECG = [[0, 0], [0.1, 0], [0.16, 0.12], [0.22, 0], [0.27, 0], [0.29, -0.1], [0.32, 1], [0.355, -0.28], [0.38, 0], [0.5, 0.03], [0.6, 0.22], [0.7, 0], [1, 0]];

function voltAt(phase) {
  const next = ECG.findIndex(([at]) => at > phase);
  if (next < 1) return 0;
  const [[from, low], [to, high]] = [ECG[next - 1], ECG[next]];
  return low + ((phase - from) / (to - from)) * (high - low);
}

/** Draw as many beats as the heart rate says there were. Points carry the beats counted so far. */
function ecgOf(points, now, span) {
  const start = now - span;
  const out = [];
  points.forEach((point, index) => {
    const from = Math.max(point.ts, start);
    const to = Math.max(from, Math.min(now, points[index + 1]?.ts ?? now));
    if (to <= start || to === from) return;
    const beatMs = 60_000 / point.bpm;
    const beatsAt = (ts) => point.beats + (ts - point.ts) / beatMs;
    const [first, last] = [beatsAt(from), beatsAt(to)];
    out.push([from, voltAt(first % 1)]);
    for (let beat = Math.floor(first); beat <= last; beat++) {
      for (const [at, volt] of ECG) {
        if (beat + at > first && beat + at < last) out.push([point.ts + (beat + at - point.beats) * beatMs, volt]);
      }
    }
    if (index === points.length - 1) out.push([to, voltAt(last % 1)]);
  });
  return out;
}
