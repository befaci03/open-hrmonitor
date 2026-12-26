import { api } from "./api.js";
import { confirmAction, field, guarded, h, isLocalPage, select, toast } from "./dom.js";
import { t } from "./i18n.js";

const KINDS = {
  deck: {
    label: "Stream Deck/OpenDeck",
    about: t("Gives your keys a link of their own. Automations can play animations on them, and a key press can start an automation."),
    start: () => ({ kind: "deck", widget_id: null }),
  },
  custom: {
    label: t("Custom"),
    about: t("For your own programs, bots and lights. They get every reading and can start automations."),
    start: () => ({ kind: "custom", protocol: "sdk", signals: true }),
  },
  discord: {
    label: t("Discord status"),
    about: t("Shows your heart rate below your name while you measure. Discord has to run on the computer of the server."),
    start: () => ({ kind: "discord", application_id: "", details: "♥ {bpm} BPM", state: "{zone_name}", elapsed: true }),
  },
};
const PROTOCOLS = [
  ["sdk", t("SDK Protocol WebSockets (recommended)")],
  ["sdk_webrtc", t("SDK Protocol WebRTC")],
  ["json", "WebSockets JSON"],
  ["msgpack", "WebSockets JSON+msgpack"],
  ["zlib_stream", "WebSockets JSON+zlib-stream"],
  ["webrtc", "WebRTC"],
];
const PROTOCOL_NOTES = {
  sdk: t("For our libraries: npm, Go, C#, Python, Rust and C. They connect again by themselves, and a reading takes only 13 bytes."),
  sdk_webrtc: t("The same over WebRTC, for web pages that use our npm package."),
  json: t("Plain text. The easiest one without a library."),
  msgpack: t("Binary messages, a little smaller. You send msgpack as well."),
  zlib_stream: t("All messages form one compressed stream, which makes them several times smaller. You send plain JSON."),
  webrtc: t("For web pages and games. Send your offer as text with POST, and the answer comes back."),
};

const socketBase = () => location.origin.replace(/^http/, "ws");

/** Link to paste into the app, depending on what it speaks. */
export function linkOf({ token, config }) {
  if (config.kind === "deck") return `${location.origin}/w/${token}`;
  if (config.kind === "custom") return config.protocol.endsWith("webrtc") ? `${location.origin}/rtc/${token}` : `${socketBase()}/ws/integration/${token}`;
  return "";
}

export const signalLinkOf = ({ token }, name) => `${location.origin}/hook/${token}/${name || "name"}`;
export const takesSignals = ({ config }) => config.kind === "deck" || config.signals === true;
export const takesEvents = ({ config }) => config.kind !== "discord";

function linkField(label, link, hint) {
  const input = h("input", { class: "link", readOnly: true, value: link, onfocus: () => input.select() });
  const copy = h("button", { type: "button", class: "button", onclick: async () => {
    input.select();
    // Plain LAN addresses have no clipboard API.
    if (navigator.clipboard) await navigator.clipboard.writeText(link).catch(() => {});
    else document.execCommand("copy");
    toast(t("Link copied."));
  } }, t("Copy link"));
  return h("div", { class: "field" }, field(label, input), h("div", { class: "row" }, copy), hint && h("small", {}, hint));
}

/** The list on the Automations page. */
export function integrationsSection(context, integrations, signal) {
  const list = h("ul", { class: "cards integrations" });
  const card = (integration) => {
    const { id, name, enabled, connected, error, config } = integration;
    const on = h("input", { type: "checkbox", checked: enabled, "aria-label": t`${name} is on` });
    on.addEventListener("change", guarded(() => save(integration, { enabled: on.checked })));
    const status = !enabled ? t("Off") : connected > 1 ? t`${connected} connections` : connected ? t("Connected") : t("Not connected");
    return h(
      "li",
      { class: `card automation ${enabled ? "" : "is-off"}` },
      h("div", { class: "automation-head" }, h("h2", {}, h("a", { href: `#/automations/integration/${id}` }, name)), on),
      KINDS[config.kind].label !== name && h("p", {}, KINDS[config.kind].label, config.kind === "custom" ? `, ${PROTOCOLS.find(([key]) => key === config.protocol)[1]}` : ""),
      h("p", { class: `status ${enabled && connected ? "status-on" : ""}` }, status),
      enabled && error && h("p", { class: "problem" }, error),
    );
  };
  const paint = () => {
    list.replaceChildren(...integrations.map(card));
    list.hidden = !integrations.length;
  };
  paint();
  context.addEventListener("integrations", guarded(async () => {
    integrations = await api.get("/integrations");
    if (!signal.aborted) paint();
  }), { signal });
  return h(
    "section",
    { class: "guides" },
    h("h2", {}, t("Integrations")),
    h("p", { class: "intro" }, t("Lasting connections to other apps. They follow your heart rate, and automations can talk to them.")),
    list,
    h("div", { class: "row" }, h("a", { class: "button", href: "#/automations/integration/new" }, t("Add integration"))),
  );
}

const save = ({ id, name, enabled, device_id, config }, changes) => api.put(`/integrations/${id}`, { name, enabled, device_id, config, ...changes });

export async function integrationPage(main, context, id, signal) {
  const [all, widgets] = await Promise.all([api.get("/integrations"), api.get("/widgets")]);
  if (signal.aborted) return;
  const known = all.find((one) => one.id === Number(id));
  if (id !== "new" && !known) {
    location.hash = "#/automations";
    return;
  }
  const draft = structuredClone(known) ?? { name: "", enabled: true, device_id: null, config: KINDS.deck.start() };
  let saved = JSON.stringify(draft);
  addEventListener("beforeunload", (event) => JSON.stringify(draft) !== saved && event.preventDefault(), { signal });

  const text = (target, key, props) => {
    const input = h("input", { value: target[key], ...props });
    input.addEventListener("input", () => { target[key] = input.value; });
    return input;
  };
  const checkbox = (target, key) => {
    const input = h("input", { type: "checkbox", checked: target[key] });
    input.addEventListener("change", () => { target[key] = input.checked; });
    return input;
  };
  const picker = (options, value, onPick) => {
    const input = select(options, value);
    input.addEventListener("change", () => onPick(input.value));
    return input;
  };

  const box = h("fieldset", {});
  function show() {
    const { config } = draft;
    const fields = {
      deck: () => [
        field(t("Show this widget"), picker([["", t("The default look")], ...widgets.map((one) => [one.id, one.name])], config.widget_id ?? "", (value) => { config.widget_id = value ? Number(value) : null; }), t("Keys with the Heart rate action have a look of their own, and only take the readings from here.")),
      ],
      custom: () => [
        field(t("Protocol"), picker(PROTOCOLS, config.protocol, (value) => {
          config.protocol = value;
          show();
        }), PROTOCOL_NOTES[config.protocol]),
        field(t("May start automations"), checkbox(config, "signals"), t("Those with “Another app sends a signal”.")),
      ],
      discord: () => [
        field(t("Application ID"), text(config, "application_id", { required: true, pattern: "\\d{17,20}", inputMode: "numeric", spellcheck: false }), t("Create an application at discord.com/developers and copy the ID from its General Information page. Its name is what Discord shows above your status, for example “Heart rate”.")),
        field(t("First line"), text(config, "details", { maxLength: 128 }), t("You can use {bpm}, {min}, {avg}, {max}, {percent}, {zone}, {zone_name}, {hrv} and {battery}.")),
        field(t("Second line"), text(config, "state", { maxLength: 128 })),
        field(t("Show for how long"), checkbox(config, "elapsed")),
        h("p", { class: "hint" }, t("Discord takes a new status every 15 seconds at most. Everyone who can see your profile can see it.")),
      ],
    }[config.kind]();
    box.replaceChildren(
      h("legend", {}, t("Set it up")),
      ...fields,
      field(t("Follow this device"), picker([["", t("Whichever is measuring")], ...context.devices.map((one) => [one.id, one.name])], draft.device_id ?? "", (value) => { draft.device_id = value ? Number(value) : null; })),
    );
  }

  const kinds = h("div", { class: "kind-picker", role: "group", "aria-label": t("Type") });
  function paintKinds() {
    kinds.replaceChildren(...Object.entries(KINDS).map(([key, { label, about, start }]) => h("button", {
      type: "button",
      "aria-pressed": String(draft.config.kind === key),
      onclick: () => {
        const automatic = !draft.name || Object.values(KINDS).some((kind) => kind.label === draft.name);
        draft.config = start();
        if (automatic) name.value = draft.name = label;
        paintKinds();
        show();
        paintLinks();
      },
    }, h("strong", {}, label), h("span", {}, about))));
  }

  const links = h("div", { class: "settings automation-editor" });
  function paintLinks() {
    if (!known) return;
    const link = linkOf(known);
    const intro = {
      deck: t("Paste this link into “Widget link, all keys” in the settings of any key."),
      custom: known.config.protocol?.startsWith("sdk")
        ? t("Pass this link to the library. docs/SDK.md lists them, with an example for each.")
        : t("Connect your app to this link. docs/INTEGRATIONS.md has examples and lists all messages."),
      discord: "",
    }[known.config.kind];
    links.replaceChildren(...(link ? [h(
      "fieldset",
      {},
      h("legend", {}, t("Connect it")),
      h("p", { class: "intro" }, intro, t(" Anyone who has it can follow your heart rate, so keep it to yourself.")),
      linkField(t("Link"), link),
      takesSignals(known) && linkField(t("Signal link"), signalLinkOf(known), t("For apps that can only open a link. Put the name of the signal at the end.")),
      isLocalPage() && h("p", { class: "hint" }, t("If the app runs on another computer, replace localhost with the address of this one.")),
    )] : []));
  }

  const name = text(draft, "name", { class: "quiet-input title-input", required: true, maxLength: 64, placeholder: t("Name"), "aria-label": t("Name of the integration") });
  const submit = guarded(async (event) => {
    event.preventDefault();
    const { name, enabled, device_id, config } = draft;
    if (known) await save(draft, {});
    else {
      const created = await api.post("/integrations", { name, enabled, device_id, config });
      saved = JSON.stringify(draft);
      toast(t("Integration added."));
      location.hash = `#/automations/integration/${created.id}`;
      return;
    }
    saved = JSON.stringify(draft);
    Object.assign(known, structuredClone(draft));
    paintLinks();
    toast(t("Integration saved."));
  });
  const rotate = guarded(async () => {
    const sure = await confirmAction({ title: t("Create a new link?"), body: t("The old one stops working right away."), action: t("Create a new link") });
    if (!sure) return;
    await api.post(`/integrations/${known.id}/rotate`);
    known.token = draft.token = (await api.get("/integrations")).find((one) => one.id === known.id).token;
    saved = JSON.stringify({ ...JSON.parse(saved), token: known.token });
    paintLinks();
    toast(t("New link created."));
  });
  const remove = guarded(async () => {
    const sure = await confirmAction({ title: t`Delete ${known.name}?`, body: t("Its link stops working right away."), action: t("Delete integration") });
    if (!sure) return;
    await api.delete(`/integrations/${known.id}`);
    saved = JSON.stringify(draft);
    location.hash = "#/automations";
  });

  paintKinds();
  show();
  paintLinks();
  if (!known) name.value = draft.name = KINDS.deck.label;
  main.append(
    h(
      "form",
      { class: "settings automation-editor", onsubmit: submit },
      h(
        "div",
        { class: "page-head" },
        h("a", { class: "back", href: "#/automations", "aria-label": t("Back to all automations") }, "‹"),
        name,
        h("button", { class: "button button-primary" }, known ? t("Save") : t("Add integration")),
      ),
      !known && h("fieldset", {}, h("legend", {}, t("Type")), kinds),
      box,
    ),
    links,
    ...(known ? [h(
      "div",
      { class: "row" },
      takesEvents(known) && h("button", { type: "button", class: "button button-quiet", onclick: rotate }, t("Create a new link")),
      h("button", { type: "button", class: "button button-quiet", onclick: remove }, t("Delete integration")),
    )] : []),
  );
}
