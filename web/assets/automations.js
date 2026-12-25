import { api } from "./api.js";
import { confirmAction, field, guarded, h, segmented, select, toast } from "./dom.js";
import { triggerDrawing } from "./drawings.js";
import { listOf, plural, t } from "./i18n.js";
import { integrationPage, integrationsSection, signalLinkOf, takesEvents, takesSignals } from "./integrations.js";
import { ago } from "./live.js";

/** What can set an automation off, by group. `lasts` marks those that also have an end. */
const TRIGGERS = {
  above: { group: t("Heart rate"), label: t("My heart rate goes above"), lasts: true, start: { bpm: 150 } },
  below: { group: t("Heart rate"), label: t("My heart rate drops below"), lasts: true, start: { bpm: 60 } },
  between: { group: t("Heart rate"), label: t("My heart rate is between"), lasts: true, start: { low: 120, high: 150 } },
  exactly: { group: t("Heart rate"), label: t("My heart rate is exactly"), start: { bpm: 69 } },
  rise: { group: t("Heart rate"), label: t("My heart rate jumps up"), start: { by: 25, within_s: 15 } },
  fall: { group: t("Heart rate"), label: t("My heart rate falls quickly"), start: { by: 25, within_s: 30 } },
  steady: { group: t("Heart rate"), label: t("My heart rate stays steady"), lasts: true, start: { by: 4, within_s: 30 } },
  zone: { group: t("Effort zones"), label: t("I am in an effort zone"), lasts: true, start: { from: 4, to: 5 } },
  zone_up: { group: t("Effort zones"), label: t("I reach a harder zone"), start: {} },
  zone_down: { group: t("Effort zones"), label: t("I drop to an easier zone"), start: {} },
  zone_time: { group: t("Effort zones"), label: t("I spent some time in a zone"), start: { from: 4, minutes: 10 } },
  measuring: { group: t("Session"), label: t("I start measuring"), lasts: true, start: {} },
  stopped: { group: t("Session"), label: t("I stop measuring"), start: {} },
  record: { group: t("Session"), label: t("I reach a new high for this session"), start: {} },
  low: { group: t("Session"), label: t("I reach a new low for this session"), start: {} },
  every: { group: t("Again and again"), label: t("Every few seconds or minutes while measuring"), start: { minutes: 0, seconds: 30 } },
  beats: { group: t("Again and again"), label: t("After a number of heartbeats"), start: { count: 1000 } },
  hrv_below: { group: t("Body and device"), label: t("My variability drops below"), lasts: true, start: { ms: 20 } },
  hrv_above: { group: t("Body and device"), label: t("My variability goes above"), lasts: true, start: { ms: 60 } },
  battery_below: { group: t("Body and device"), label: t("The battery of my device is below"), lasts: true, start: { percent: 20 } },
  connected: { group: t("Body and device"), label: t("My device connects"), lasts: true, start: {} },
  disconnected: { group: t("Body and device"), label: t("My device disconnects"), start: {} },
  signal: { group: t("Other apps"), label: t("Another app sends a signal"), start: { integration_id: 0, name: "" } },
};

const ACTIONS = {
  widget: [t("This server"), t("Play a widget animation"), () => ({ type: "widget", widget_id: 0, event: "" })],
  notice: [t("This server"), t("Show a message on the dashboard"), () => ({ type: "notice", text: t("{bpm} BPM. Time to breathe!") })],
  automation: [t("This server"), t("Switch another automation on or off"), () => ({ type: "automation", automation_id: 0, enabled: true })],
  wait: [t("This server"), t("Wait a moment"), () => ({ type: "wait", ms: 5000 })],
  obs_scene: ["OBS", t("Switch the scene"), () => ({ type: "obs_scene", scene: "" })],
  obs_source: ["OBS", t("Show or hide a source"), () => ({ type: "obs_source", scene: "", source: "", show: true })],
  obs_text: ["OBS", t("Change the text of a source"), () => ({ type: "obs_text", source: "", text: "{bpm} BPM" })],
  obs_filter: ["OBS", t("Turn a filter on or off"), () => ({ type: "obs_filter", source: "", filter: "", enabled: true })],
  obs_mute: ["OBS", t("Mute or unmute"), () => ({ type: "obs_mute", source: "", mute: true })],
  obs_control: ["OBS", t("Record, save a replay, stream"), () => ({ type: "obs_control", command: "save_replay" })],
  web: [t("Other apps"), t("Send an HTTP request"), () => ({ type: "web", method: "get", url: "", headers: [], body: "" })],
  discord: [t("Other apps"), t("Post to Discord"), () => ({ type: "discord", url: "", text: t("My heart is at {bpm} BPM!"), name: "", card: true })],
  integration: [t("Other apps"), t("Send to an integration"), () => ({ type: "integration", integration_id: 0, name: "", text: "" })],
};
const COMMANDS = [
  ["save_replay", t("Save the replay")], ["start_replay", t("Start the replay buffer")], ["stop_replay", t("Stop the replay buffer")],
  ["start_record", t("Start recording")], ["pause_record", t("Pause recording")], ["resume_record", t("Resume recording")], ["stop_record", t("Stop recording")],
  ["start_stream", t("Start streaming")], ["stop_stream", t("Stop streaming")],
  ["start_camera", t("Start the virtual camera")], ["stop_camera", t("Stop the virtual camera")],
];
const METHODS = ["get", "post", "put", "patch", "delete"];

const PLACEHOLDERS = t("You can use {bpm}, {min}, {avg}, {max}, {percent}, {zone}, {zone_name}, {hrv} and {battery}.");

/** A select with headings. `entries` are [key, group, label]. */
function grouped(entries, value, props = {}) {
  const groups = Map.groupBy(entries, ([, group]) => group);
  const input = h("select", props, [...groups].map(([group, items]) => {
    const options = items.map(([key, , label]) => h("option", { value: key }, label));
    return group ? h("optgroup", { label: group }, options) : options;
  }));
  input.value = value;
  return input;
}

/** Starting points for requests. */
const SERVICES = {
  streamerbot: ["Streamer.bot", "http://127.0.0.1:7474/DoAction", '{"action": {"name": "Name of the action"}, "args": {"bpm": "{bpm}"}}'],
  ntfy: [t("ntfy, a message to my phone"), "https://ntfy.sh/your-topic", t("My heart is at {bpm} BPM")],
  homeassistant: ["Home Assistant", "http://homeassistant.local:8123/api/webhook/…", '{"bpm": {bpm}, "zone": {zone}}'],
};

const TEMPLATES = [
  [t("Something else"), t("New automation"), "above", {}, [], []],
  [t("Panic mode"), t("Panic mode"), "above", { for_s: 5 }, ["widget"], []],
  [t("Scene for tense moments"), t("Tense scene"), "zone", { for_s: 10, cooldown_s: 60 }, ["obs_scene"], ["obs_scene"]],
  [t("Celebrate a new high"), t("New high"), "record", { cooldown_s: 60 }, ["widget"], []],
  [t("Jump scare"), t("Jump scare"), "rise", { cooldown_s: 30 }, ["widget"], []],
  [t("Show my camera while measuring"), t("Heart cam"), "measuring", {}, ["obs_source"], ["obs_source"]],
  [t("Clip the scary moments"), t("Scary clip"), "rise", { cooldown_s: 60 }, ["wait", "obs_control"], []],
  [t("Tell my Discord server"), "Discord", "zone", { for_s: 10, cooldown_s: 300 }, ["discord"], []],
  [t("Charge my watch"), t("Charge me"), "battery_below", {}, ["notice"], []],
];

const seconds = (number) => plural(number, "{0} second", "{0} seconds");
const minutes = (number) => plural(number, "{0} minute", "{0} minutes");

function describeTrigger({ trigger, for_s: wait }, zones) {
  const zone = (number) => zones.names[number - 1] || t`zone ${number}`;
  const text = {
    above: () => t`my heart rate is above ${trigger.bpm} BPM`,
    below: () => t`my heart rate is below ${trigger.bpm} BPM`,
    between: () => t`my heart rate is between ${trigger.low} and ${trigger.high} BPM`,
    zone: () => (trigger.from === trigger.to ? t`I am in ${zone(trigger.from)}` : t`I am in ${zone(trigger.from)} to ${zone(trigger.to)}`),
    rise: () => t`my heart rate jumps up by ${trigger.by} BPM within ${trigger.within_s} seconds`,
    fall: () => t`my heart rate falls by ${trigger.by} BPM within ${trigger.within_s} seconds`,
    record: () => t("I reach a new high"),
    measuring: () => t("I am measuring"),
    stopped: () => t("I stop measuring"),
    exactly: () => t`my heart rate is exactly ${trigger.bpm} BPM`,
    steady: () => t`my heart rate stays within ${trigger.by} BPM for ${trigger.within_s} seconds`,
    zone_up: () => t("I reach a harder zone"),
    zone_down: () => t("I drop to an easier zone"),
    zone_time: () => (trigger.from < 5 ? t`I spent ${minutes(trigger.minutes)} in ${zone(trigger.from)} or harder` : t`I spent ${minutes(trigger.minutes)} in ${zone(trigger.from)}`),
    low: () => t("I reach a new low"),
    beats: () => t`my heart beat another ${trigger.count} times`,
    hrv_below: () => t`my variability is below ${trigger.ms} ms`,
    hrv_above: () => t`my variability is above ${trigger.ms} ms`,
    battery_below: () => t`the battery is below ${trigger.percent} %`,
    connected: () => t("my device is connected"),
    disconnected: () => t("my device disconnects"),
    signal: () => t`an app sends “${trigger.name}”`,
    every: () => {
      if (trigger.minutes + trigger.seconds === 1) return trigger.minutes ? t("another minute went by") : t("another second went by");
      if (trigger.minutes === 1) return t`another minute and ${seconds(trigger.seconds)} went by`;
      return t`another ${listOf([trigger.minutes && minutes(trigger.minutes), trigger.seconds && seconds(trigger.seconds)].filter(Boolean))} went by`;
    },
  }[trigger.type]();
  return wait && TRIGGERS[trigger.type].lasts ? t`${text} for ${seconds(wait)}` : text;
}

function describeAction(action, { widgets, automations, integrations }) {
  switch (action.type) {
    case "notice":
      return t`show “${action.text}”`;
    case "wait":
      return t`wait ${seconds(action.ms / 1000)}`;
    case "automation": {
      const name = automations.find(({ id }) => id === action.automation_id)?.name ?? t("a deleted automation");
      return action.enabled ? t`switch ${name} on` : t`switch ${name} off`;
    }
    case "integration":
      return t`send “${action.name}” to ${integrations.find(({ id }) => id === action.integration_id)?.name ?? t("a deleted integration")}`;
    case "discord":
      return t("post to Discord");
    case "obs_text":
      return t`change “${action.source}” in OBS`;
    case "obs_filter":
      return action.enabled ? t`turn “${action.filter}” on in OBS` : t`turn “${action.filter}” off in OBS`;
    case "obs_mute":
      return action.mute ? t`mute “${action.source}” in OBS` : t`unmute “${action.source}” in OBS`;
    case "obs_control":
      return t`${COMMANDS.find(([key]) => key === action.command)[1].toLowerCase()} in OBS`;
    case "widget":
      return t`play “${action.event}” in ${widgets.find(({ id }) => id === action.widget_id)?.name ?? t("a deleted widget")}`;
    case "obs_scene":
      return t`switch OBS to “${action.scene}”`;
    case "obs_source":
      return action.show ? t`show “${action.source}” in OBS` : t`hide “${action.source}” in OBS`;
    default:
      return URL.canParse(action.url) ? t`call ${new URL(action.url).host}` : t("open a link");
  }
}

export function automationsPage(main, context, [id, ...rest], signal) {
  const show = guarded(async () => {
    if (id === "integration") {
      await integrationPage(main, context, rest[0], signal);
      return;
    }
    const [automations, widgets, integrations] = await Promise.all([api.get("/automations"), api.get("/widgets"), api.get("/integrations")]);
    if (signal.aborted) return;
    const automation = automations.find((candidate) => candidate.id === Number(id));
    if (id === "new" || automation) editor(main, context, automation, { widgets, automations, integrations }, signal);
    else overview(main, context, automations, { widgets, integrations }, signal);
  });
  show();
}

function overview(main, context, automations, { widgets, integrations }, signal) {
  const list = h("ul", { class: "cards automations" });

  function card(automation) {
    const { rule, last_run: run } = automation;
    const enabled = h("input", { type: "checkbox", checked: automation.enabled, "aria-label": t`${automation.name} is on` });
    enabled.addEventListener("change", guarded(async () => {
      const { name, device_id, rule } = automation;
      await api.put(`/automations/${automation.id}`, { name, device_id, rule, enabled: enabled.checked });
      toast(enabled.checked ? t("Automation is on.") : t("Automation is off."));
    }));
    const does = (actions, type) => listOf(actions.map((action) => describeAction(action, { widgets, automations, integrations })), type);
    const when = describeTrigger(rule, context.settings.zones);
    const then = does(rule.then, rule.order === "all" ? "conjunction" : "disjunction");
    const status = automation.active ? t("Going on right now") : run ? t`Last ran ${ago(Date.now() - run.at)}` : automation.enabled ? t("Waiting") : t("Off");
    return h(
      "li",
      { class: `card automation ${automation.enabled ? "" : "is-off"}` },
      triggerDrawing(rule.trigger, context.settings.zones),
      h("div", { class: "automation-head" }, h("h2", {}, h("a", { href: `#/automations/${automation.id}` }, automation.name)), enabled),
      h("p", {}, then ? t`When ${when}, ${then}.` : t`When ${when}.`),
      rule.afterwards.length > 0 && h("p", {}, t`Afterwards, ${does(rule.afterwards)}.`),
      h("p", { class: `status ${automation.active ? "status-on" : ""}` }, status),
      run?.error && h("p", { class: "problem" }, run.error),
    );
  }

  const paint = () => {
    // Keep the keyboard where it is when a card changes under it.
    const focused = [...list.querySelectorAll("a, input")].indexOf(document.activeElement);
    list.replaceChildren(...automations.map(card));
    if (!automations.length) list.append(h("li", { class: "empty" }, t("No automations yet. Pick one of the ideas below, or start from scratch.")));
    if (focused >= 0) list.querySelectorAll("a, input")[focused]?.focus();
  };
  paint();
  context.addEventListener("automations", guarded(async () => {
    automations = await api.get("/automations");
    if (!signal.aborted) paint();
  }), { signal });
  const clock = setInterval(paint, 30_000);
  signal.addEventListener("abort", () => clearInterval(clock));

  main.append(
    h(
      "div",
      { class: "page-head" },
      h("h1", {}, t("Automations")),
      h("a", { class: "button button-primary", href: "#/automations/new" }, t("New automation")),
    ),
    h("p", { class: "intro" }, t("When your heart does something, let something else happen: play an animation, switch the scene in OBS or tell another app.")),
    list,
    h(
      "section",
      { class: "guides" },
      h("h2", {}, t("Ideas to start from")),
      h("div", { class: "row" }, TEMPLATES.slice(1).map(([label], index) =>
        h("a", { class: "button", href: `#/automations/new/${index + 1}` }, label))),
    ),
    obsSettings(),
    integrationsSection(context, integrations, signal),
  );
}

/** How to reach OBS. Shared by all automations. */
function obsSettings() {
  const address = h("input", { required: true, spellcheck: false, maxLength: 255 });
  const password = h("input", { type: "password", autocomplete: "off", maxLength: 1000 });
  const result = h("p", { role: "status" });
  const say = (text, bad) => {
    result.textContent = text;
    result.className = bad ? "problem" : "status status-on";
  };
  const load = guarded(async () => {
    const obs = await api.get("/obs");
    address.value = obs.address;
    password.value = "";
    password.placeholder = obs.has_password ? t("Saved") : "";
  });
  load();
  return h(
    "form",
    { class: "settings obs", onsubmit: guarded(async (event) => {
      event.preventDefault();
      // An empty field means "unchanged", because the saved password is never shown.
      await api.put("/obs", { address: address.value, password: password.value || null });
      await load();
      try {
        const scenes = await api.get("/obs/scenes");
        say(plural(scenes.length, "Connected. Found {0} scene.", "Connected. Found {0} scenes."));
      } catch (error) {
        say(error.message, true);
      }
    }) },
    h(
      "fieldset",
      {},
      h("legend", {}, "OBS"),
      h("p", { class: "intro" }, t("Only needed for scenes and sources. In OBS, open Tools, WebSocket Server Settings, enable the server and copy the password from Show Connect Info.")),
      h("div", { class: "pair-fields" }, field(t("Address"), address), field(t("Password"), password)),
      h("div", { class: "row" }, h("button", { class: "button" }, t("Save and connect")), result),
    ),
  );
}

function editor(main, context, automation, { widgets, automations, integrations }, signal) {
  const others = automations.filter((one) => one !== automation);
  const senders = integrations.filter(takesSignals);
  const receivers = integrations.filter(takesEvents);
  const [, name, type, extra, then, afterwards] = TEMPLATES[Number(location.hash.split("/")[3])] ?? TEMPLATES[0];
  const fresh = (kind) => {
    const action = ACTIONS[kind][2]();
    if (kind === "widget") action.widget_id = widgets[0]?.id ?? 0;
    if (kind === "automation") action.automation_id = others[0]?.id ?? 0;
    if (kind === "integration") action.integration_id = receivers[0]?.id ?? 0;
    return action;
  };
  const draft = structuredClone(automation) ?? {
    name,
    enabled: true,
    device_id: null,
    rule: { trigger: { type, ...TRIGGERS[type].start }, for_s: 0, cooldown_s: 0, only_from: 0, only_to: 0, chance: 100, max_runs: 0, order: "all", then: then.map(fresh), afterwards: afterwards.map(fresh), ...extra },
  };
  if (!automation && type === "measuring") draft.rule.afterwards[0].show = false;
  if (!automation && type === "battery_below") draft.rule.then[0].text = t("Your watch is at {battery} %. Charge it soon.");
  const { rule } = draft;
  let saved = JSON.stringify(draft);
  let scenes = null;

  /** Connect a control to a value. */
  const bind = (control, target, key) => {
    control.value = target[key];
    control.addEventListener("input", () => {
      if (control.type !== "number") target[key] = control.value;
      else if (control.value !== "") target[key] = Number(control.value);
    });
    return control;
  };
  const number = (target, key, min, max) => bind(h("input", { type: "number", min, max, step: 1, required: true }), target, key);

  const when = h("fieldset", {});
  const drawing = h("div", { class: "when-drawing" });
  const draw = () => drawing.replaceChildren(triggerDrawing(rule.trigger, context.settings.zones));
  // Every field of the trigger lives in this box, so this catches all of them.
  for (const type of ["input", "change"]) when.addEventListener(type, () => queueMicrotask(draw));
  function showWhen() {
    const { trigger } = rule;
    const kind = grouped(Object.entries(TRIGGERS).map(([key, { group, label }]) => [key, group, label]), trigger.type);
    kind.addEventListener("change", () => {
      rule.trigger = { type: kind.value, ...TRIGGERS[kind.value].start };
      if (kind.value === "signal") rule.trigger.integration_id = senders[0]?.id ?? 0;
      showWhen();
      showAfterwards();
      when.querySelector("select").focus();
    });
    const zone = (key) => {
      const control = select(context.settings.zones.names.map((label, index) => [index + 1, `${index + 1}, ${label}`]), trigger[key]);
      control.addEventListener("change", () => { trigger[key] = Number(control.value); });
      return control;
    };
    const pair = (...fields) => h("div", { class: "pair-fields" }, fields);
    const fields = {
      above: () => field("BPM", number(trigger, "bpm", 25, 250)),
      below: () => field("BPM", number(trigger, "bpm", 25, 250)),
      between: () => pair(field(t("From (BPM)"), number(trigger, "low", 25, 250)), field(t("To (BPM)"), number(trigger, "high", 25, 250))),
      zone: () => pair(field(t("From zone"), zone("from")), field(t("To zone"), zone("to"))),
      rise: () => pair(field(t("By (BPM)"), number(trigger, "by", 5, 200)), field(t("Within (seconds)"), number(trigger, "within_s", 2, 600))),
      fall: () => pair(field(t("By (BPM)"), number(trigger, "by", 5, 200)), field(t("Within (seconds)"), number(trigger, "within_s", 2, 600))),
      exactly: () => field("BPM", number(trigger, "bpm", 25, 250)),
      steady: () => pair(field(t("Within (BPM)"), number(trigger, "by", 1, 50)), field(t("For (seconds)"), number(trigger, "within_s", 5, 600))),
      zone_time: () => pair(field(t("Zone, or harder"), zone("from")), field(t("Minutes in total"), number(trigger, "minutes", 1, 1440))),
      every: () => pair(field(t("Minutes"), number(trigger, "minutes", 0, 1440)), field(t("Seconds"), number(trigger, "seconds", 0, 86_400))),
      beats: () => field(t("Heartbeats"), number(trigger, "count", 1, 1_000_000)),
      hrv_below: () => field(t("Milliseconds"), number(trigger, "ms", 1, 500)),
      hrv_above: () => field(t("Milliseconds"), number(trigger, "ms", 1, 500)),
      battery_below: () => field(t("Percent"), number(trigger, "percent", 1, 100)),
      signal: () => signalFields(trigger),
    }[trigger.type];
    const device = select(
      [["", t("Whichever is measuring")], ...context.devices.map((one) => [one.id, one.name])],
      draft.device_id ?? "",
    );
    device.addEventListener("change", () => { draft.device_id = device.value ? Number(device.value) : null; });
    const note = {
      record: t("The first minute of a session does not count, because nearly everything is a record then."),
      low: t("The first minute of a session does not count, because nearly everything is a record then."),
      hrv_below: t("Needs a sensor that sends single heartbeats, such as a chest strap."),
      hrv_above: t("Needs a sensor that sends single heartbeats, such as a chest strap."),
      zone_time: t("Counts once per session. Breaks in between are fine."),
    }[trigger.type];
    const limits = ["above", "below", "between", "zone"].includes(trigger.type);
    when.replaceChildren(
      h("legend", {}, t("When")),
      drawing,
      field(t("This happens"), kind, note || undefined),
      ...[fields?.()].filter(Boolean),
      h(
        "details",
        { open: rule.for_s > 0 || rule.cooldown_s > 0 || rule.only_from > 0 || rule.only_to > 0 || rule.chance < 100 || rule.max_runs > 0 || draft.device_id !== null },
        h("summary", {}, t("More options")),
        h(
          "div",
          { class: "field-group" },
          TRIGGERS[trigger.type].lasts && field(t("Only after it held for (seconds)"), number(rule, "for_s", 0, 3600), limits ? t("It ends 3 BPM past the limit, so that a heart rate right at the edge does not switch things on and off.") : undefined),
          field(t("Pause between two runs (seconds)"), number(rule, "cooldown_s", 0, 86_400)),
          pair(field(t("Only from (BPM)"), number(rule, "only_from", 0, 250)), field(t("Only up to (BPM)"), number(rule, "only_to", 0, 250), t("0 means no limit."))),
          pair(field(t("Chance (percent)"), number(rule, "chance", 1, 100)), field(t("At most per session"), number(rule, "max_runs", 0, 1000), t("0 means no limit."))),
          field(t("Follow this device"), device),
        ),
      ),
    );
  }

  function signalFields(trigger) {
    if (!senders.length) return h("p", { class: "problem" }, t("Add an integration first. It is at the bottom of the Automations page."));
    const from = select(senders.map((one) => [one.id, one.name]), trigger.integration_id);
    const name = bind(h("input", { required: true, maxLength: 32, pattern: "[a-z0-9_\\-]+", spellcheck: false }), trigger, "name");
    const link = h("p", { class: "hint signal-link" });
    const show = () => {
      const sender = senders.find((one) => one.id === trigger.integration_id);
      link.textContent = sender ? t`The app sends this signal, or opens ${signalLinkOf(sender, trigger.name)}` : "";
    };
    from.addEventListener("change", () => {
      trigger.integration_id = Number(from.value);
      show();
    });
    name.addEventListener("input", show);
    show();
    return h("div", { class: "field-group" }, h("div", { class: "pair-fields" }, field(t("From"), from), field(t("Signal"), name)), link);
  }

  const scenesList = h("datalist", { id: "obs-scenes" });
  const loadScenes = async () => {
    if (scenes) return;
    scenes = [];
    try {
      scenes = await api.get("/obs/scenes");
      scenesList.replaceChildren(...scenes.map((scene) => h("option", { value: scene.name })));
    } catch (error) {
      if (!signal.aborted) toast(t`${error.message} You can still type the names.`, "error");
    }
  };

  const onOff = (action, key, yes, no) => segmented(t("What to do"), [["true", yes], ["false", no]], String(action[key]), (value) => { action[key] = value === "true"; });

  function methodPicker(action, repaint) {
    const method = select(METHODS.map((name) => [name, name.toUpperCase()]), action.method);
    method.addEventListener("change", () => {
      action.method = method.value;
      repaint();
    });
    return method;
  }

  function headerFields(action, repaint) {
    const { headers } = action;
    return h(
      "details",
      { open: headers.length > 0 },
      h("summary", {}, t("Headers")),
      h(
        "div",
        { class: "field-group" },
        headers.map((header, index) => h(
          "div",
          { class: "header-row" },
          bind(h("input", { required: true, maxLength: 100, pattern: "[A-Za-z0-9_\\-]+", placeholder: "Authorization", "aria-label": t`Name of header ${index + 1}`, spellcheck: false }), header, "name"),
          bind(h("input", { maxLength: 2000, placeholder: "Bearer …", "aria-label": t`Value of header ${index + 1}`, spellcheck: false, autocomplete: "off" }), header, "value"),
          h("button", { type: "button", class: "button button-small button-quiet", "aria-label": t`Remove header ${index + 1}`, onclick: () => {
            headers.splice(index, 1);
            repaint();
          } }, "✕"),
        )),
        headers.length < 10 && h("button", { type: "button", class: "button button-small", onclick: () => {
          headers.push({ name: "", value: "" });
          repaint();
        } }, t("Add header")),
      ),
    );
  }

  function actionFields(action, repaint) {
    if (action.type === "widget") {
      if (!widgets.length) return [h("p", { class: "problem" }, t("Create a widget first."))];
      const widget = select(widgets.map((one) => [one.id, one.name]), action.widget_id);
      widget.addEventListener("change", () => {
        action.widget_id = Number(widget.value);
        repaint();
      });
      const events = eventsOf(widgets.find((one) => one.id === action.widget_id));
      const names = h("datalist", { id: `events-${action.widget_id}` }, events.map((event) => h("option", { value: event })));
      const event = bind(h("input", { required: true, maxLength: 32, pattern: "[a-z0-9_\\-]+", spellcheck: false, list: names.id }), action, "event");
      return [
        h("div", { class: "pair-fields" }, field(t("Widget"), widget), field(t("Event name"), event)),
        names,
        h("p", { class: "hint" }, events.length
          ? t`This widget waits for: ${events.join(", ")}.`
          : t("No animation in this widget waits for an event yet. Open the widget, add an animation and choose “When another app triggers it”.")),
      ];
    }
    if (action.type === "web") {
      const service = select([["", t("Something else")], ...Object.entries(SERVICES).map(([key, [label]]) => [key, label])], "");
      service.addEventListener("change", () => {
        if (!service.value) return;
        const [, url, body] = SERVICES[service.value];
        Object.assign(action, { method: "post", url, body });
        repaint();
      });
      return [
        field(t("Fill in an example for"), service),
        field(t("Method"), methodPicker(action, repaint)),
        field(t("Link"), bind(h("input", { type: "url", required: true, maxLength: 4000, spellcheck: false }), action, "url"), PLACEHOLDERS),
        headerFields(action, repaint),
        action.method !== "get" && field(t("Content"), bind(h("textarea", { class: "code", rows: 3, maxLength: 4000, spellcheck: false }), action, "body"), t("JSON is recognized by itself.")),
      ];
    }
    if (action.type === "notice") return [field(t("Message"), bind(h("input", { required: true, maxLength: 200 }), action, "text"), PLACEHOLDERS)];
    if (action.type === "wait") {
      const seconds = h("input", { type: "number", required: true, min: 0.1, max: 300, step: 0.1, value: action.ms / 1000 });
      seconds.addEventListener("input", () => { action.ms = Math.round(Number(seconds.value) * 1000); });
      return [field(t("Seconds"), seconds, t("What comes next in this list has to wait. Try it now waits 2 seconds at most."))];
    }
    if (action.type === "automation") {
      if (!others.length) return [h("p", { class: "problem" }, t("There is no other automation yet."))];
      const which = select(others.map((one) => [one.id, one.name]), action.automation_id);
      which.addEventListener("change", () => { action.automation_id = Number(which.value); });
      return [field(t("Automation"), which), onOff(action, "enabled", t("Switch on"), t("Switch off"))];
    }
    if (action.type === "integration") {
      if (!receivers.length) return [h("p", { class: "problem" }, t("Add an integration first. It is at the bottom of the Automations page."))];
      const to = select(receivers.map((one) => [one.id, one.name]), action.integration_id);
      to.addEventListener("change", () => {
        action.integration_id = Number(to.value);
        repaint();
      });
      const isDeck = receivers.find((one) => one.id === action.integration_id)?.config.kind === "deck";
      return [
        h("div", { class: "pair-fields" }, field(t("Integration"), to), field(t("Event name"), bind(h("input", { required: true, maxLength: 32, pattern: "[a-z0-9_\\-]+", spellcheck: false }), action, "name"))),
        isDeck
          ? h("p", { class: "hint" }, t("Plays the animations with this event name on keys that show the widget of the integration."))
          : field(t("Text"), bind(h("input", { maxLength: 4000 }), action, "text"), PLACEHOLDERS),
      ];
    }
    if (action.type === "discord") {
      const card = h("input", { type: "checkbox", checked: action.card });
      card.addEventListener("change", () => { action.card = card.checked; });
      return [
        field(t("Webhook link"), bind(h("input", { type: "url", required: true, maxLength: 500, spellcheck: false, placeholder: "https://discord.com/api/webhooks/…" }), action, "url"), t("In Discord, open the settings of a channel, then Integrations, Webhooks.")),
        field(t("Message"), bind(h("textarea", { rows: 2, required: true, maxLength: 1900 }), action, "text"), PLACEHOLDERS),
        field(t("Name"), bind(h("input", { maxLength: 80, placeholder: t("The name of the webhook") }), action, "name")),
        field(t("On a card in the color of the effort zone"), card),
      ];
    }
    if (action.type === "obs_control") {
      const command = select(COMMANDS, action.command);
      command.addEventListener("change", () => { action.command = command.value; });
      return [field(t("Do this"), command)];
    }
    loadScenes();
    if (["obs_text", "obs_filter", "obs_mute"].includes(action.type)) {
      const all = [...new Set(scenes?.flatMap((one) => one.sources) ?? [])];
      const names = h("datalist", { id: `all-${Math.random().toString(36).slice(2)}` }, all.map((value) => h("option", { value })));
      const source = field(t("Source"), bind(h("input", { required: true, maxLength: 200, list: names.id }), action, "source"));
      return [names, {
        obs_text: () => [source, field(t("Text"), bind(h("input", { maxLength: 4000 }), action, "text"), PLACEHOLDERS)],
        obs_filter: () => [h("div", { class: "pair-fields" }, source, field(t("Filter"), bind(h("input", { required: true, maxLength: 200 }), action, "filter"))), onOff(action, "enabled", t("Turn on"), t("Turn off"))],
        obs_mute: () => [source, onOff(action, "mute", t("Mute"), t("Unmute"))],
      }[action.type]()].flat();
    }
    const scene = bind(h("input", { required: true, maxLength: 200, list: "obs-scenes" }), action, "scene");
    if (action.type === "obs_scene") return [field(t("Scene"), scene, t("Reach OBS through the settings at the bottom of the Automations page."))];
    const sources = h("datalist", { id: `sources-${Math.random().toString(36).slice(2)}` });
    const source = bind(h("input", { required: true, maxLength: 200, list: sources.id }), action, "source");
    source.addEventListener("focus", () => {
      const known = scenes?.find((one) => one.name === action.scene)?.sources ?? [];
      sources.replaceChildren(...known.map((value) => h("option", { value })));
    });
    return [
      h("div", { class: "pair-fields" }, field(t("Scene"), scene), field(t("Source"), source)),
      sources,
      onOff(action, "show", t("Show"), t("Hide")),
    ];
  }

  function orderPicker() {
    const order = select([["all", t("Do all of them, one after the other")], ["random", t("Do one of them by chance")], ["turns", t("Do one of them, taking turns")]], rule.order);
    order.addEventListener("change", () => { rule.order = order.value; });
    return order;
  }

  function actionList(box, title, intro, actions) {
    const repaint = () => actionList(box, title, intro, actions);
    const add = grouped([["", "", t("Add something to do")], ...Object.entries(ACTIONS).map(([key, [group, label]]) => [key, group, label])], "", { "aria-label": t`${title}: add something to do` });
    add.addEventListener("change", () => {
      actions.push(fresh(add.value));
      repaint();
      box.querySelector(".motion:last-of-type :is(input, select)")?.focus();
    });
    const attempt = guarded(async () => {
      if (!box.closest("form").reportValidity()) return;
      const errors = (await api.post("/automations/try", { actions })).filter(Boolean);
      if (errors.length) errors.forEach((error) => toast(error, "error"));
      else toast(t("That worked."));
    });
    box.replaceChildren(...[
      h("legend", {}, title),
      ...(intro ? [h("p", { class: "intro" }, intro)] : []),
      ...actions.map((action, index) => h(
        "div",
        { class: "motion", role: "group", "aria-label": ACTIONS[action.type][1] },
        h(
          "div",
          { class: "automation-head" },
          h("h3", {}, ACTIONS[action.type][1]),
          index > 0 && h("button", { type: "button", class: "button button-small button-quiet", onclick: () => {
            [actions[index - 1], actions[index]] = [actions[index], actions[index - 1]];
            repaint();
          } }, t("Move up")),
          h("button", { type: "button", class: "button button-small button-quiet", onclick: () => {
            actions.splice(index, 1);
            repaint();
          } }, t("Remove")),
        ),
        actionFields(action, repaint),
      )),
      actions === rule.then && actions.length > 1 && field(t("When there are several"), orderPicker()),
      h("div", { class: "row" }, actions.length < 10 && add, actions.length > 0 && h("button", { type: "button", class: "button", onclick: attempt }, t("Try it now"))),
    ].filter(Boolean));
  }

  const thenBox = h("fieldset", {});
  const afterwardsBox = h("fieldset", {});
  function showAfterwards() {
    afterwardsBox.hidden = !TRIGGERS[rule.trigger.type].lasts;
    actionList(afterwardsBox, t("Afterwards"), t("Happens once when it is over, for example to switch back. Also when you stop measuring or turn this automation off."), rule.afterwards);
  }

  const isDirty = () => JSON.stringify(draft) !== saved;
  const save = guarded(async () => {
    const body = structuredClone(draft);
    if (afterwardsBox.hidden) body.rule.afterwards = [];
    if (automation) await api.put(`/automations/${automation.id}`, body);
    else await api.post("/automations", body);
    saved = JSON.stringify(draft);
    toast(t("Automation saved."));
    location.hash = "#/automations";
  });
  const remove = guarded(async () => {
    const sure = await confirmAction({ title: t`Delete ${draft.name}?`, body: t("It stops right away. This cannot be undone."), action: t("Delete automation") });
    if (!sure) return;
    await api.delete(`/automations/${automation.id}`);
    saved = JSON.stringify(draft);
    location.hash = "#/automations";
  });
  addEventListener("beforeunload", (event) => isDirty() && event.preventDefault(), { signal });

  showWhen();
  draw();
  actionList(thenBox, t("Do this"), null, rule.then);
  showAfterwards();
  main.append(
    h(
      "form",
      { class: "settings automation-editor", onsubmit: (event) => {
        event.preventDefault();
        save();
      } },
      h(
        "div",
        { class: "page-head" },
        h("a", { class: "back", href: "#/automations", "aria-label": t("Back to all automations") }, "‹"),
        bind(h("input", { class: "quiet-input title-input", required: true, maxLength: 64, "aria-label": t("Name of the automation") }), draft, "name"),
        h("button", { class: "button button-primary" }, t("Save")),
      ),
      when,
      thenBox,
      afterwardsBox,
      scenesList,
      automation && h("div", { class: "row" }, h("button", { type: "button", class: "button button-quiet", onclick: remove }, t("Delete automation"))),
    ),
  );
}

/** Names of the events that a widget reacts to. Code can react to any, so it is not searched. */
function eventsOf(widget) {
  if (!widget || widget.config.mode === "code") return [];
  const { mode, layout, preset } = widget.config;
  const animations = mode === "custom" ? layout.elements.flatMap((element) => element.animations) : preset.heart_animations;
  return [...new Set(animations.filter(({ timing }) => timing === "event").map(({ event }) => event))];
}
