import { api, whenSignedOut } from "./api.js";
import { automationsPage } from "./automations.js";
import { dataPage } from "./data.js";
import { h, toast } from "./dom.js";
import { devicesPage } from "./devices.js";
import { t, useLanguage } from "./i18n.js";
import { livePage } from "./live.js";
import { settingsPage } from "./settings.js";
import { signInPage } from "./sign-in.js";
import { openStream } from "./stream.js";
import { widgetsPage } from "./widgets.js";

const app = document.getElementById("app");

const PAGES = {
  live: [t("Live"), livePage],
  data: [t("Data"), dataPage],
  widgets: [t("Widgets"), widgetsPage],
  automations: [t("Automations"), automationsPage],
  devices: [t("Devices"), devicesPage],
  settings: [t("Settings"), settingsPage],
};

/**
 * What every page can use. Events are "recent", "hr", "idle", "devices", "settings", "automations",
 * "integrations", "online", "connection" and "reconnected". The latest state is kept, so that pages can draw themselves right away.
 */
const context = Object.assign(new EventTarget(), {
  settings: null,
  devices: [],
  reading: null,
  recent: [],
  connected: true,
  emit(type) {
    this.dispatchEvent(new Event(type));
  },
  /** Readings age while they wait, so correct their age before showing them again. */
  currentReading() {
    if (!this.reading) return null;
    return { ...this.reading, age_ms: Date.now() - this.reading.ts };
  },
  recentPoints() {
    return this.recent.map(({ ts, bpm }) => ({ age_ms: Date.now() - ts, bpm }));
  },
  deviceName(id) {
    return this.devices.find((device) => device.id === id)?.name ?? t("Unknown device");
  },
});

let stream;
let leavePage;

function applyTheme(theme) {
  if (theme === "auto") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
}

/** Buttons, lines and marks in a color of your own, with text on it that can be read. */
function applyAccent(accent) {
  const { style } = document.documentElement;
  const [red, green, blue] = [1, 3, 5].map((start) => (parseInt(accent.slice(start, start + 2), 16) / 255) ** 2.2);
  const isLight = 0.2126 * red + 0.7152 * green + 0.0722 * blue > 0.3;
  const colors = { "--pen": accent, "--pen-ink": isLight ? "#1c1426" : "#ffffff", "--spread": `${accent}33` };
  for (const [name, value] of Object.entries(colors)) {
    if (accent) style.setProperty(name, value);
    else style.removeProperty(name);
  }
}

async function loadSettings() {
  context.settings = await api.get("/settings");
  useLanguage(context.settings.language);
  applyTheme(context.settings.theme);
  applyAccent(context.settings.accent);
  context.emit("settings");
}

/** Whatever changed while the connection was gone went past us. */
function catchUp() {
  loadSettings().catch(() => {});
  loadDevices().catch(() => {});
  context.emit("automations");
  context.emit("integrations");
  context.emit("online");
  context.emit("reconnected");
}

async function loadDevices() {
  context.devices = await api.get("/devices");
  context.emit("devices");
}

function beep() {
  const audio = new AudioContext();
  const oscillator = audio.createOscillator();
  const volume = audio.createGain();
  volume.gain.setValueAtTime(0.15, audio.currentTime);
  volume.gain.exponentialRampToValueAtTime(0.001, audio.currentTime + 0.35);
  oscillator.frequency.value = 880;
  oscillator.connect(volume).connect(audio.destination);
  oscillator.onended = () => audio.close();
  oscillator.start();
  oscillator.stop(audio.currentTime + 0.35);
}

function onMessage(message) {
  switch (message.type) {
    case "recent":
      context.recent = message.points.map((point) => ({ ts: Date.now() - point.age_ms, bpm: point.bpm }));
      context.emit("recent");
      break;
    case "hr": {
      const startedAlert = message.alert && context.reading?.alert !== message.alert;
      context.reading = { ...message, ts: Date.now() - message.age_ms };
      if (context.recent.at(-1)?.ts !== context.reading.ts) {
        context.recent.push({ ts: context.reading.ts, bpm: message.bpm });
        if (context.recent.length > 1200) context.recent.shift();
      }
      if (startedAlert && context.settings.alert_sound) beep();
      context.emit("hr");
      break;
    }
    case "idle":
      context.reading = null;
      context.emit("idle");
      break;
    case "devices_changed":
      loadDevices().catch(() => {});
      break;
    case "automations_changed":
      context.emit("automations");
      break;
    case "online_changed":
      context.emit("online");
      break;
    case "integrations_changed":
      context.emit("integrations");
      break;
    case "notice":
      toast(message.text);
      break;
    case "settings_changed":
      loadSettings().catch(() => {});
      break;
  }
}

function setConnected(connected) {
  context.connected = connected;
  document.getElementById("offline-banner")?.toggleAttribute("hidden", connected);
  context.emit("connection");
}

function showPage() {
  const [name, ...rest] = location.hash.replace(/^#\/?/, "").split("/");
  const key = name in PAGES ? name : "live";
  const [title, page] = PAGES[key];
  leavePage?.();
  document.title = `${title} | Open HR Monitor`;
  for (const link of document.querySelectorAll(".nav a")) {
    if (link.dataset.page === key) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  const main = document.querySelector("main");
  main.className = `page page-${key}`;
  main.replaceChildren();
  // Pages own an AbortController signal for their listeners, so leaving one cleans up after it.
  const controller = new AbortController();
  const destroy = page(main, context, rest, controller.signal);
  leavePage = () => {
    controller.abort();
    destroy?.();
  };
}

function shell() {
  return [
    h(
      "header",
      { class: "top" },
      h("a", { class: "brand", href: "#/live" }, h("img", { src: "/assets/icon.svg", alt: "", width: 28, height: 28 }), "Open HR Monitor"),
      h(
        "nav",
        { class: "nav", "aria-label": t("Main") },
        Object.entries(PAGES).map(([key, [title]]) => h("a", { href: `#/${key}`, dataset: { page: key } }, title)),
      ),
    ),
    h("p", { id: "offline-banner", class: "banner", role: "status", hidden: true }, t("Connection to the server lost. Trying again.")),
    h("div", { id: "problems" }),
    h("main", {}),
  ];
}

/** Tell the owner when this server is set up in a way that puts them at risk. */
async function showProblems() {
  const { problems } = await api.get("/network");
  document.getElementById("problems")?.replaceChildren(
    ...problems.map((problem) => h("p", { class: "banner", role: "alert" }, problem)),
  );
}

async function signedIn() {
  await Promise.all([loadSettings(), loadDevices()]);
  app.replaceChildren(...shell());
  stream = openStream("/ws/live", {
    onMessage,
    onUp: (again) => {
      setConnected(true);
      if (again) catchUp();
    },
    onDown: () => setConnected(false),
    onRefused: signedOut,
  });
  addEventListener("hashchange", showPage);
  showPage();
  showProblems().catch(() => {});
}

async function signedOut() {
  removeEventListener("hashchange", showPage);
  stream?.close();
  stream = undefined;
  leavePage?.();
  leavePage = undefined;
  context.reading = null;
  context.recent = [];
  await start();
}

async function start() {
  try {
    const status = await api.get("/status");
    if (status.username) await signedIn();
    else signInPage(app, status, start);
  } catch (error) {
    app.replaceChildren(
      h(
        "main",
        { class: "gate" },
        h("h1", {}, t("The dashboard did not load")),
        h("p", {}, error.message),
        h("button", { class: "button button-primary", onclick: start }, t("Try again")),
      ),
    );
  }
}

let signingOut = false;
whenSignedOut(() => {
  // Several requests can fail together; one trip to the sign-in page is enough.
  if (signingOut || !stream) return;
  signingOut = true;
  toast(t("You were signed out."));
  signedOut().finally(() => {
    signingOut = false;
  });
});
start();
