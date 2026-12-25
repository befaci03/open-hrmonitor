import { api } from "./api.js";
import { confirmAction, guarded, h, isLocalPage, toast } from "./dom.js";
import { ago } from "./live.js";

const KINDS = {
  wear_os: "Galaxy Watch or other Wear OS watch",
  tizen: "Galaxy Watch with Tizen",
  health_connect: "Phone, synced from Samsung Health",
  ble_strap: "Phone, from a Bluetooth heart rate sensor",
  simulator: "Simulator",
  other: "Other",
};

const GUIDES = [
  ["Galaxy Watch 4 and newer", "Install the watch app, tap Pair and type the code. Works on any Wear OS watch."],
  ["Galaxy Watch, Active, Active2, Watch3", "Install the Tizen app, then enter the server address and the code."],
  ["Galaxy Fit", "Bands cannot run apps. Install the phone app and pick Samsung Health as the source. Readings arrive with a delay."],
  ["Chest straps and other sensors", "Install the phone app and pick Bluetooth sensor as the source."],
];

function battery({ battery: percent, charging }) {
  const level = h("span", { class: "battery-level" });
  level.style.width = `${percent}%`;
  const low = percent <= 20 && !charging;
  return h(
    "span",
    { class: `battery ${low ? "is-low" : ""}`, title: charging ? "Charging" : "Battery" },
    h("span", { class: "battery-icon", "aria-hidden": "true" }, level),
    `${percent} %`,
    charging && h("span", { class: "visually-hidden" }, ", charging"),
    charging && h("span", { "aria-hidden": "true" }, "⚡"),
  );
}

export function devicesPage(main, context, _, signal) {
  const list = h("ul", { class: "cards" });
  main.append(
    h(
      "div",
      { class: "page-head" },
      h("h1", {}, "Devices"),
      h("button", { class: "button button-primary", onclick: guarded(() => pair(context)) }, "Pair a device"),
    ),
    list,
    h(
      "section",
      { class: "guides" },
      h("h2", {}, "What you can connect"),
      h("dl", {}, GUIDES.map(([name, text]) => h("div", {}, h("dt", {}, name), h("dd", {}, text)))),
    ),
  );

  function show() {
    // Do not pull the text field out from under someone who is typing a new name.
    if (list.contains(document.activeElement) && document.activeElement.matches("input")) return;
    list.replaceChildren(...context.devices.map(card));
    if (!context.devices.length) list.append(h("li", { class: "empty" }, "No devices yet. Pair one to get started."));
  }

  function card(device) {
    const name = h("input", { class: "quiet-input", value: device.name, maxLength: 64, "aria-label": "Device name" });
    name.addEventListener("change", guarded(async () => {
      await api.put(`/devices/${device.id}`, { name: name.value });
      toast("Name saved.");
    }));
    name.addEventListener("keydown", (event) => event.key === "Enter" && name.blur());
    name.addEventListener("blur", () => setTimeout(show));
    const remove = guarded(async () => {
      const sure = await confirmAction({
        title: `Remove ${device.name}?`,
        body: "It stops sending readings and its history is deleted. You can pair it again later.",
        action: "Remove device",
      });
      if (!sure) return;
      await api.delete(`/devices/${device.id}`);
      toast("Device removed.");
    });
    const [state, text] = device.measuring && device.online
      ? ["status-on", "Measuring"]
      : device.online
        ? ["status-quiet", "Connected, but not measuring"]
        : ["", `Last seen ${ago(Date.now() - device.last_seen)}`];
    return h(
      "li",
      { class: "card device" },
      h("div", { class: "device-state" }, h("span", { class: `status ${state}` }, text), device.battery !== null && battery(device)),
      name,
      h("p", {}, device.model || KINDS[device.kind] || KINDS.other),
      h("button", { class: "button button-quiet", onclick: remove }, "Remove"),
    );
  }

  context.addEventListener("devices", show, { signal });
  const clock = setInterval(show, 30_000);
  show();
  return () => clearInterval(clock);
}

async function pair(context) {
  const { code, expires_in_s: lifetime } = await api.post("/pairing");
  const known = new Set(context.devices.map((device) => device.id));
  const deadline = Date.now() + lifetime * 1000;
  const countdown = h("p", { class: "pair-time" });
  const controller = new AbortController();
  const { addresses, local_only: localOnly } = await api.get("/network");
  // The dashboard may be open on the server itself, where "localhost" is of no use to a watch.
  const address = !isLocalPage()
    ? (location.protocol === "https:" ? location.origin : location.host)
    : addresses[0] ?? "the address of this computer on your network";

  const dialog = h(
    "dialog",
    { class: "dialog pair", "aria-label": "Pair a device" },
    h("h2", {}, "Type this code on your device"),
    h("p", { class: "pair-code", "aria-label": [...code].join(" ") }, `${code.slice(0, 3)} ${code.slice(3)}`),
    countdown,
    localOnly
      ? h("p", { class: "problem" }, "Devices cannot reach this server: it only listens on this computer. Start it without --bind to change that.")
      : h("p", {}, "The app usually finds this server by itself. If it does not, enter ", h("strong", { class: "address" }, address), "."),
    !localOnly && addresses.length > 1 && isLocalPage() && h("p", { class: "hint" }, `If that does not work, try ${addresses.slice(1, 4).join(" or ")}.`),
    h("form", { method: "dialog", class: "row row-end" }, h("button", { class: "button" }, "Cancel")),
  );

  const tick = () => {
    const left = Math.max(0, Math.round((deadline - Date.now()) / 1000));
    countdown.textContent = left
      ? `Valid for ${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`
      : "This code expired. Close this window and start again.";
  };
  const clock = setInterval(tick, 1000);
  tick();

  context.addEventListener("devices", () => {
    const added = context.devices.find((device) => !known.has(device.id));
    if (!added) return;
    toast(`${added.name} is paired.`);
    dialog.close("paired");
  }, { signal: controller.signal });

  dialog.addEventListener("close", () => {
    clearInterval(clock);
    controller.abort();
    dialog.remove();
    if (dialog.returnValue !== "paired") api.delete("/pairing").catch(() => {});
  });
  document.body.append(dialog);
  dialog.showModal();
}
