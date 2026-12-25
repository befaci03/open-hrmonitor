import { t } from "./i18n.js";

/** Sounds of widgets, made on the spot. Nothing is downloaded except for sounds of your own. */

export const CUES = [
  ["beat", t("With every heartbeat")],
  ["zone_up", t("When you reach a higher zone")],
  ["zone_down", t("When you drop to a lower zone")],
  ["alert_high", t("When the high alert starts")],
  ["alert_low", t("When the low alert starts")],
  ["start", t("When readings start")],
  ["stop", t("When readings stop")],
  ["event", t("When another app triggers it")],
];
export const VOICES = [
  ["heart", t("Heartbeat")],
  ["deep", t("Deep heartbeat")],
  ["monitor", t("Hospital monitor")],
  ["tick", t("Tick")],
  ["drum", t("Drum")],
  ["drop", t("Water drop")],
  ["chime", t("Chime")],
  ["alarm", t("Alarm")],
  ["file", t("My own sound")],
];
export const SOUND = { cue: "beat", voice: "heart", volume: 60, intensify: false, from: 0, event: "", url: "" };

/** One note: a wave that starts at `from` hertz, slides to `to` and dies away. */
function note(context, out, { at = 0, from, to = from, length, level = 1, type = "sine", attack = 0.004 }) {
  const start = context.currentTime + at;
  const wave = new OscillatorNode(context, { type, frequency: from });
  const gain = new GainNode(context, { gain: 0 });
  wave.frequency.setValueAtTime(from, start);
  wave.frequency.exponentialRampToValueAtTime(Math.max(1, to), start + length);
  gain.gain.setValueAtTime(0.0001, start);
  gain.gain.exponentialRampToValueAtTime(level, start + attack);
  gain.gain.exponentialRampToValueAtTime(0.0001, start + length);
  wave.connect(gain).connect(out);
  wave.start(start);
  wave.stop(start + length + 0.05);
}

const PLAY = {
  heart(context, out, { bpm }) {
    // The second thud follows sooner when the heart is in a hurry.
    const gap = Math.min(0.3, (60 / bpm) * 0.32);
    note(context, out, { from: 95, to: 42, length: 0.16 });
    note(context, out, { at: gap, from: 120, to: 55, length: 0.12, level: 0.65 });
  },
  deep(context, out, { bpm }) {
    const gap = Math.min(0.32, (60 / bpm) * 0.34);
    note(context, out, { from: 62, to: 28, length: 0.3 });
    note(context, out, { from: 124, to: 40, length: 0.09, level: 0.35, type: "triangle" });
    note(context, out, { at: gap, from: 74, to: 32, length: 0.24, level: 0.7 });
  },
  monitor(context, out) {
    note(context, out, { from: 988, length: 0.11, level: 0.4, attack: 0.01 });
  },
  tick(context, out) {
    note(context, out, { from: 2200, to: 900, length: 0.03, level: 0.5, type: "triangle" });
  },
  drum(context, out) {
    note(context, out, { from: 190, to: 48, length: 0.28, type: "triangle" });
  },
  drop(context, out) {
    note(context, out, { from: 420, to: 1250, length: 0.12, level: 0.5 });
  },
  chime(context, out) {
    [784, 988, 1319].forEach((from, index) => note(context, out, { at: index * 0.09, from, length: 0.9, level: 0.32 }));
  },
  alarm(context, out) {
    [880, 660, 880, 660].forEach((from, index) => note(context, out, { at: index * 0.16, from, length: 0.15, level: 0.28, type: "square" }));
  },
};

export class SoundBoard {
  #context = null;
  #files = new Map();
  #sounds = [];

  setSounds(sounds) {
    this.#sounds = sounds;
    for (const { voice, url } of sounds) if (voice === "file" && url) this.#load(url);
  }

  get isEmpty() {
    return !this.#sounds.length;
  }

  /** Browsers stay silent until somebody touches the page. OBS does not ask for that. */
  get isBlocked() {
    return !this.isEmpty && this.#open().state === "suspended";
  }

  unlock() {
    return this.#open().resume();
  }

  /** Play everything that waits for this. `name` belongs to events. */
  cue(cue, { bpm = 80, percent = 50, name } = {}) {
    for (const sound of this.#sounds) {
      if (sound.cue !== cue) continue;
      if (cue === "event" && sound.event !== name) continue;
      if (cue === "beat" && bpm < sound.from) continue;
      this.play(sound, { bpm, percent });
    }
  }

  async play(sound, { bpm = 80, percent = 50 } = {}) {
    const context = this.#open();
    // Beats that piled up while the browser was silent would all come out at once.
    if (context.state !== "running") return;
    const boost = sound.intensify ? Math.min(1, 0.25 + percent / 130) : 1;
    // Ears are not linear: half the slider should sound half as loud.
    const out = new GainNode(context, { gain: (sound.volume / 100) ** 2 * boost });
    out.connect(context.destination);
    if (sound.voice === "file") {
      const buffer = await this.#load(sound.url);
      if (!buffer) return;
      const source = new AudioBufferSourceNode(context, { buffer });
      source.connect(out);
      source.start();
    } else PLAY[sound.voice](context, out, { bpm });
  }

  close() {
    this.#context?.close();
    this.#context = null;
  }

  #open() {
    this.#context ??= new AudioContext({ latencyHint: "interactive" });
    return this.#context;
  }

  #load(url) {
    if (!url) return Promise.resolve(null);
    if (!this.#files.has(url)) {
      const loading = fetch(url)
        .then((response) => (response.ok ? response.arrayBuffer() : Promise.reject(new Error(t("not found")))))
        .then((bytes) => this.#open().decodeAudioData(bytes))
        .catch(() => null);
      this.#files.set(url, loading);
    }
    return this.#files.get(url);
  }
}
