// Previews without a watch. The website of a gallery (gallery-srv) uses this file as well.
import { WidgetView, zoneOf } from "./widget-view.js";

/** Made-up readings around a chosen heart rate, so previews look alive. */
export function sampleReading(bpm, zones) {
  return { bpm, percent: Math.round((bpm / zones.max_hr) * 100), zone: zoneOf(bpm, zones), alert: null, age_ms: 0, hrv: 42, battery: 80, min: Math.max(25, bpm - 41), avg: Math.max(25, bpm - 14), max: bpm + 23 };
}

export function feedSample(view, bpm, zones) {
  view.setRecent(Array.from({ length: 120 }, (_, index) => {
    const age = 119 - index;
    const wobble = Math.sin(age / 6) * 9 + Math.sin(age / 2.3) * 3;
    return { age_ms: age * 1000, bpm: Math.round(bpm + wobble) };
  }));
  view.setReading(sampleReading(bpm, zones));
}

/** Put the pictures of a widget into it, and leave out those from elsewhere: loading them would tell someone. */
function withPictures(resolved, pictures = {}) {
  const own = (url) => (String(pictures[url] ?? "").startsWith("data:image/") ? pictures[url] : "");
  const copy = structuredClone(resolved);
  copy.layout.background.url = own(copy.layout.background.url);
  for (const element of copy.layout.elements) element.url = own(element.url);
  return copy;
}

/** Show a widget of somebody else. Whoever calls this makes sure that it holds no code. */
export function showOffer(stage, resolved, pictures) {
  const { zones, layout } = resolved;
  const view = new WidgetView(stage);
  view.setWidget({ ...withPictures(resolved, pictures), animate: false, stale_after_s: 86_400, sounds: [] });
  // Some only show up when it gets exciting.
  const isPicky = layout.elements.some(({ condition }) => condition.kind !== "always");
  feedSample(view, isPicky ? Math.round(zones.max_hr * 0.88) : 128, zones);
  return view;
}
