/**
 * Plays the animations of widget elements. The built-in movements live in effects.json, which the
 * OpenDeck plugin reads as well; plugins/opendeck/src/motion.rs is the Rust twin of this file.
 */

export const EFFECTS = await (await fetch("/assets/effects.json")).json();

const REST = { at: 0, scale: 100, x: 0, y: 0, rotate: 0, skew: 0, opacity: 100 };

export const ANIMATION = {
  effect: "beat", timing: "heart", duration_ms: 1000, strength: 100, intensify: false, stages: [],
  event: "", repeat: 1, only_during_event: false, frames: [], linear: false,
};

/** Sorted frames that start and end somewhere, whatever was typed into the editor. */
function framesOf(animation) {
  const source = animation.effect === "custom" ? animation : EFFECTS[animation.effect];
  const frames = source.frames.map((frame) => ({ ...REST, ...frame })).sort((a, b) => a.at - b.at);
  if (frames[0]?.at !== 0) frames.unshift(REST);
  if (frames.at(-1).at !== 100) frames.push({ ...REST, at: 100 });
  return { frames, linear: Boolean(source.linear) };
}

/** Length of one cycle, or null when there is no heart rate to follow. */
export function cycleOf(animation, bpm) {
  if (animation.timing === "heart") return bpm ? 60_000 / bpm : null;
  if (animation.timing !== "stages") return animation.duration_ms;
  const reached = animation.stages.filter((stage) => bpm >= stage.from).sort((a, b) => b.from - a.from);
  return (reached[0] ?? animation).duration_ms;
}

export class Motion {
  #node;
  #element;
  #animation;
  #pulse;
  #playing = null;

  /** `pulse` returns the current `{ bpm, percent }`, with a bpm of null while offline. */
  constructor(node, element, animation, pulse) {
    this.#node = node;
    this.#element = element;
    this.#animation = animation;
    this.#pulse = pulse;
    if (animation.timing === "event" && animation.only_during_event) node.style.opacity = 0;
  }

  /** Get going if this animation runs by itself. */
  start() {
    const { timing } = this.#animation;
    if (this.#playing || timing === "event" || timing === "heart") return;
    this.#play(1);
    // Join in where the cycle would be by now, so that edits do not make it jump.
    this.#playing.currentTime = document.timeline.currentTime % this.#playing.effect.getTiming().duration;
  }

  /** Called once per heartbeat. */
  beat() {
    if (this.#animation.timing === "heart") this.#play(1);
  }

  trigger(name) {
    if (this.#animation.timing === "event" && this.#animation.event === name) this.#play(this.#animation.repeat);
  }

  stop() {
    if (this.#playing) this.#playing.onfinish = null;
    this.#playing?.cancel();
    this.#playing = null;
  }

  #play(iterations) {
    const { bpm, percent } = this.#pulse();
    const duration = cycleOf(this.#animation, bpm);
    this.stop();
    if (!duration) return;
    this.#playing = this.#node.animate(this.#keyframes(percent), { duration, iterations });
    this.#playing.onfinish = () => {
      this.#playing = null;
      // Every cycle looks up the heart rate again, so speed changes never cut one short.
      this.start();
    };
  }

  #keyframes(percent) {
    const { w, h: height } = this.#element;
    const boost = this.#animation.intensify ? 0.4 + (percent ?? 50) / 80 : 1;
    const k = (this.#animation.strength / 100) * boost;
    const { frames, linear } = framesOf(this.#animation);
    return frames.map(({ at, scale, x, y, rotate, skew, opacity }) => ({
      offset: at / 100,
      easing: linear ? "linear" : "ease-in-out",
      opacity: Math.min(1, Math.max(0, 1 + (opacity / 100 - 1) * k)),
      transform: `translate(${(x / 100) * w * k}px, ${(y / 100) * height * k}px) rotate(${rotate * k}deg) skewX(${skew * k}deg) scale(${Math.max(0, 1 + (scale / 100 - 1) * k)})`,
    }));
  }
}
