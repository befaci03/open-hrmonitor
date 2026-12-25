import { SoundBoard } from "./sounds.js";
import { openStream } from "./stream.js";
import { WidgetView } from "./widget-view.js";

const host = document.getElementById("widget");
const board = new SoundBoard();
let reading = null;
let delay = 0;

const view = new WidgetView(host, {
  onMoment: (cue, name) => board.cue(cue, { ...reading, name }),
});
const token = location.pathname.split("/")[2];

function show(message) {
  if (message.type === "recent") view.setRecent(message.points);
  else if (message.type === "hr") {
    reading = message;
    view.setReading(message);
  } else if (message.type === "event") view.trigger(message.name);
  else if (message.type === "idle") view.setIdle();
}

const stream = openStream("/ws/widget", {
  hello: { type: "auth", token },
  onMessage(message) {
    if (message.type === "config") {
      // Changes of the design show right away. Only what the heart does is held back.
      delay = message.widget.delay_ms;
      board.setSounds(message.widget.sounds);
      view.setWidget(message.widget);
      offerSound();
    } else if (delay) setTimeout(show, delay, message);
    else show(message);
  },
  onRefused() {
    view.destroy();
    board.close();
    // Never put an error message on someone's stream. Browsers get an explanation.
    if (window.obsstudio) return;
    notice("This widget link no longer works. Copy the current one from the Widgets page of your dashboard.");
  },
});

function notice(text) {
  const note = document.createElement("p");
  note.className = "notice";
  note.textContent = text;
  host.append(note);
  return note;
}

/** Outside of OBS, a browser wants a click before it makes any noise. */
function offerSound() {
  if (window.obsstudio || !board.isBlocked || document.querySelector(".sound-hint")) return;
  const hint = document.createElement("button");
  hint.className = "sound-hint";
  hint.textContent = "Turn sound on";
  document.body.append(hint);
  document.addEventListener("pointerdown", () => {
    board.unlock();
    hint.remove();
  }, { once: true });
}

addEventListener("pagehide", () => stream.close());
