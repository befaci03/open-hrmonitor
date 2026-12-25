/**
 * Plays the animations of widget elements. The built-in movements live in effects.json, which the
 * OpenDeck plugin reads as well; plugins/opendeck/src/motion.rs is the Rust twin of this file.
 */

export const EFFECTS = await (await fetch("/assets/effects.json")).json();

export const FRAME = {
  at: 0, scale: 100, x: 0, y: 0, rotate: 0, skew: 0, opacity: 100, scale_x: 100, scale_y: 100, blur: 0, hue: 0, brightness: 100,
};

export const ANIMATION = {
  effect: "beat", timing: "heart", duration_ms: 1000, beats: 1, delay_ms: 0, easing: "auto", reverse: false,
  only_from: 0, only_to: 0, strength: 100, intensify: false, stages: [], event: "", repeat: 1,
  only_during_event: false, frames: [], linear: false,
};

const EASINGS = {
  smooth: "ease-in-out",
  linear: "linear",
  springy: "cubic-bezier(0.34, 1.56, 0.64, 1)",
  jumpy: "step-end",
};
/** These run all the time, the others wait for something. */
const LOOPS = ["fixed", "stages"];

/** Sorted frames that start and end somewhere, whatever was typed into the editor. */
function framesOf(animation) {
  const source = animation.effect === "custom" ? animation : EFFECTS[animation.effect];
  let frames = source.frames.map((frame) => ({ ...FRAME, ...frame }));
  if (animation.reverse) frames = frames.map((frame) => ({ ...frame, at: 100 - frame.at }));
  frames.sort((a, b) => a.at - b.at);
  if (frames[0]?.at !== 0) frames.unshift(FRAME);
  if (frames.at(-1).at !== 100) frames.push({ ...FRAME, at: 100 });
  const easing = EASINGS[animation.easing] ?? (source.linear ? "linear" : "ease-in-out");
  return { frames, easing };
}

/** Length of one cycle, or null when there is no heart rate to follow. */
export function cycleOf(animation, bpm) {
  if (animation.timing === "heart") return bpm ? (60_000 * animation.beats) / bpm : null;
  if (animation.timing !== "stages") return animation.duration_ms;
  const reached = animation.stages.filter((stage) => bpm >= stage.from).sort((a, b) => b.from - a.from);
  return (reached[0] ?? animation).duration_ms;
}

function isWanted({ only_from: from, only_to: to }, bpm) {
  if (!bpm) return !from && !to;
  return bpm >= from && (!to || bpm <= to);
}

export class Motion {
  #node;
  #element;
  #animation;
  #pulse;
  #playing = null;
  #beats = 0;

  /** `pulse` returns the current `{ bpm, percent }`, with a bpm of null while offline. */
  constructor(node, element, animation, pulse) {
    this.#node = node;
    this.#element = element;
    this.#animation = animation;
    this.#pulse = pulse;
    if (animation.timing === "event" && animation.only_during_event) node.style.opacity = 0;
  }

  /** Get going if this animation runs by itself. Safe to call again at any time. */
  start() {
    if (this.#playing || !LOOPS.includes(this.#animation.timing)) return;
    if (!this.#play(1)) return;
    // Join in where the cycle would be by now, so that edits do not make it jump.
    const { duration } = this.#playing.effect.getTiming();
    const now = document.timeline.currentTime - this.#animation.delay_ms;
    this.#playing.currentTime = ((now % duration) + duration) % duration;
  }

  /** Called once per heartbeat. */
  beat() {
    if (this.#animation.timing !== "heart") return;
    if (this.#beats % this.#animation.beats === 0) this.#play(1, this.#animation.delay_ms);
    this.#beats++;
  }

  /** Something happened: `appear`, `change` or `zone`. */
  cue(timing) {
    if (this.#animation.timing === timing) this.#play(this.#animation.repeat, this.#animation.delay_ms);
  }

  trigger(name) {
    if (this.#animation.timing === "event" && this.#animation.event === name) this.#play(this.#animation.repeat, this.#animation.delay_ms);
  }

  stop() {
    if (this.#playing) this.#playing.onfinish = null;
    this.#playing?.cancel();
    this.#playing = null;
  }

  #play(iterations, delay = 0) {
    const { bpm, percent } = this.#pulse();
    const duration = cycleOf(this.#animation, bpm);
    this.stop();
    if (!duration || !isWanted(this.#animation, bpm)) return false;
    // While something waits for its entrance, it must not stand on the stage already.
    const fill = this.#animation.timing === "appear" ? "backwards" : "none";
    this.#playing = this.#node.animate(this.#keyframes(percent), { duration, iterations, delay, fill });
    this.#playing.onfinish = () => {
      this.#playing = null;
      // Every cycle looks up the heart rate again, so speed changes never cut one short.
      this.start();
    };
    return true;
  }

  #keyframes(percent) {
    const { w, h: height } = this.#element;
    const boost = this.#animation.intensify ? 0.4 + (percent ?? 50) / 80 : 1;
    const k = (this.#animation.strength / 100) * boost;
    const { frames, easing } = framesOf(this.#animation);
    // Filters are expensive, so only where they do something.
    const filtered = frames.some((frame) => frame.blur || frame.hue || frame.brightness !== 100);
    const part = (value) => 1 + (value / 100 - 1) * k;
    return frames.map(({ at, scale, x, y, rotate, skew, opacity, scale_x: across, scale_y: down, blur, hue, brightness }) => ({
      offset: at / 100,
      easing,
      opacity: Math.min(1, Math.max(0, part(opacity))),
      transform: `translate(${(x / 100) * w * k}px, ${(y / 100) * height * k}px) rotate(${rotate * k}deg) skewX(${skew * k}deg) scale(${Math.max(0, part(scale)) * part(across)}, ${Math.max(0, part(scale)) * part(down)})`,
      ...(filtered && { filter: `blur(${blur * k}px) hue-rotate(${hue}deg) brightness(${Math.max(0, part(brightness))})` }),
    }));
  }
}
