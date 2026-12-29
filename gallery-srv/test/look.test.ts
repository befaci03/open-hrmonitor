// The previews of a gallery have to look like the real thing, which is drawn by Rust.
import { expect, test } from "bun:test";
// @ts-expect-error It has no types.
import { resolve } from "../public/js/look.js";
import examples from "./looks.json";

/** Rust counts with less precision. */
const rounded = (value: unknown) => JSON.parse(JSON.stringify(value), (_, one) => (typeof one === "number" ? Math.round(one * 100) / 100 : one));

test("previews look like in the dashboard", () => {
  expect(examples.length).toBeGreaterThan(14);
  for (const { config, resolved } of examples) expect(rounded(resolve(config))).toEqual(rounded(resolved));
});

test("nonsense from strangers is replaced", () => {
  const url = "/i/x";
  const { layout } = resolve({
    mode: "custom",
    layout: { width: 1e9, height: "x", background: { colors: ["url(https://a.example)", 3] }, elements: [
      { kind: "constructor" }, null, "x",
      { kind: "particles", count: 1e9, color: "red", font: "x\"; }", x: Number.NaN, url, animations: Array(500).fill({ frames: Array(500).fill(3) }) },
    ] },
  });
  expect(layout).toMatchObject({ width: 3840, height: 160, background: { colors: ["#1d1722", "#5b2140"] } });
  const last = layout.elements.at(-1);
  expect(last).toMatchObject({ kind: "particles", count: 60, color: "#ffffff", font: "Archivo", url });
  expect([last.animations.length, last.animations[0].frames.length]).toEqual([4, 20]);
  for (const config of [{}, { preset: 3 }, { preset: { style: "constructor" } }, { mode: "custom", layout: 3 }]) {
    expect(resolve(config).layout.elements).toHaveLength(3);
  }
});
