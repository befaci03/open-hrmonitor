import { api } from "./api.js";
import { controls, redrawable } from "./controls.js";
import { field, guarded, h, toast } from "./dom.js";
import { t } from "./i18n.js";
import { CUES, SOUND, SoundBoard, VOICES } from "./sounds.js";

const labelOf = (options, value) => options.find(([key]) => key === value)[1];

/** The sounds of a widget, with a button to hear each of them. */
export function soundFields({ sounds, onChange }) {
  let list = sounds;
  let open = -1;
  const board = new SoundBoard();
  const write = (index, changes) => {
    list = list.map((sound, at) => (at === index ? { ...sound, ...changes } : sound));
    onChange(list);
  };
  const restructure = (next) => {
    list = next;
    onChange(list);
    root.redraw();
  };
  const hear = guarded(async (sound) => {
    if (sound.voice === "file" && !sound.url) throw new Error(t("Choose a sound file first."));
    await board.unlock();
    board.play(sound, { bpm: 80, percent: 60 });
  });

  function soundEditor(sound, index) {
    const read = () => list[index];
    const make = controls({ read, write: (changes) => write(index, changes) });
    const structural = controls({ read, write: (changes) => write(index, changes), done: () => root.redraw() });
    const file = h("input", { type: "file", accept: "audio/*,.mp3,.ogg,.wav,.flac,.m4a,.webm" });
    file.addEventListener("change", guarded(async () => {
      const [picked] = file.files;
      if (!picked) return;
      const { url } = await api.upload("POST", "/sounds", picked);
      write(index, { url });
      toast(t("Sound uploaded."));
      hear(read());
    }));
    const details = h(
      "details",
      { class: "motion", open: index === open },
      h("summary", {}, `${labelOf(VOICES, sound.voice)}, ${labelOf(CUES, sound.cue).toLowerCase()}`),
      structural.choice(t("When"), "cue", CUES, { also: (cue) => (cue === "event" && !sound.event ? { event: "cheer" } : {}) }),
      sound.cue === "event" && make.text(t("Event name"), "event", { maxLength: 32, pattern: "[a-z0-9_\\-]+", required: true, spellcheck: false, hint: t("Put it at the end of the trigger link.") }),
      sound.cue === "beat" && make.whole(t("Only from (BPM)"), "from", { min: 0, max: 250, hint: t("Stays silent below. 0 plays every beat.") }),
      structural.choice(t("Sound"), "voice", VOICES),
      sound.voice === "file" && field(sound.url ? t("Replace the file") : t("File"), file, t("MP3, Ogg, WAV, FLAC, WebM or M4A, up to 2 MB.")),
      make.slider(t("Volume"), "volume"),
      make.toggle(t("Louder at a higher heart rate"), "intensify"),
      h(
        "div",
        { class: "row" },
        h("button", { type: "button", class: "button button-small", onclick: () => hear(read()) }, t("Listen")),
        h("button", { type: "button", class: "button button-small button-quiet", onclick: () => {
          open = -1;
          restructure(list.filter((_, at) => at !== index));
        } }, t("Remove sound")),
      ),
    );
    details.addEventListener("toggle", () => {
      if (details.open) open = index;
      else if (open === index) open = -1;
    });
    return details;
  }

  const root = redrawable("motions", () => [
    list.map(soundEditor),
    list.length < 10 && h("button", { type: "button", class: "button button-small", onclick: () => {
      open = list.length;
      restructure([...list, { ...SOUND }]);
    } }, t("Add sound")),
  ]);
  root.close = () => board.close();
  return root;
}
