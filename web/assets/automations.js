import { api } from "./api.js";
import { confirmAction, field, guarded, h, segmented, select, toast } from "./dom.js";
import { triggerDrawing } from "./drawings.js";
import { ago } from "./live.js";

/** What can set an automation off. `lasts` marks those that also have an end. */
const TRIGGERS = {
  above: { label: "My heart rate goes above", lasts: true, start: { bpm: 150 } },
  below: { label: "My heart rate drops below", lasts: true, start: { bpm: 60 } },
  between: { label: "My heart rate is between", lasts: true, start: { low: 120, high: 150 } },
  zone: { label: "I am in an effort zone", lasts: true, start: { from: 4, to: 5 } },
  rise: { label: "My heart rate jumps up", start: { by: 25, within_s: 15 } },
  fall: { label: "My heart rate falls quickly", start: { by: 25, within_s: 30 } },
  record: { label: "I reach a new high for this session", start: {} },
  measuring: { label: "I start measuring", lasts: true, start: {} },
  stopped: { label: "I stop measuring", start: {} },
  every: { label: "Every few minutes while measuring", start: { minutes: 15 } },
};

const ACTIONS = {
  widget: ["Play a widget animation", () => ({ type: "widget", widget_id: 0, event: "" })],
  obs_scene: ["Switch the OBS scene", () => ({ type: "obs_scene", scene: "" })],
  obs_source: ["Show or hide an OBS source", () => ({ type: "obs_source", scene: "", source: "", show: true })],
  web: ["Open a link", () => ({ type: "web", method: "get", url: "", body: "" })],
};

const PLACEHOLDERS = "You can use {bpm}, {min}, {avg}, {max}, {percent}, {zone} and {zone_name}.";

/** Starting points for the Open a link action. */
const SERVICES = {
  streamerbot: ["Streamer.bot", "http://127.0.0.1:7474/DoAction", '{"action": {"name": "Name of the action"}, "args": {"bpm": "{bpm}"}}'],
  discord: ["Discord", "https://discord.com/api/webhooks/…", '{"content": "My heart is at {bpm} BPM!"}'],
  homeassistant: ["Home Assistant", "http://homeassistant.local:8123/api/webhook/…", '{"bpm": {bpm}, "zone": {zone}}'],
};

const TEMPLATES = [
  ["Something else", "New automation", "above", {}, [], []],
  ["Panic mode", "Panic mode", "above", { for_s: 5 }, ["widget"], []],
  ["Scene for tense moments", "Tense scene", "zone", { for_s: 10, cooldown_s: 60 }, ["obs_scene"], ["obs_scene"]],
  ["Celebrate a new high", "New high", "record", { cooldown_s: 60 }, ["widget"], []],
  ["Jump scare", "Jump scare", "rise", { cooldown_s: 30 }, ["widget"], []],
  ["Show my camera while measuring", "Heart cam", "measuring", {}, ["obs_source"], ["obs_source"]],
];

function describeTrigger({ trigger, for_s: wait }, zones) {
  const zone = (number) => zones.names[number - 1] || `zone ${number}`;
  const text = {
    above: () => `my heart rate is above ${trigger.bpm} BPM`,
    below: () => `my heart rate is below ${trigger.bpm} BPM`,
    between: () => `my heart rate is between ${trigger.low} and ${trigger.high} BPM`,
    zone: () => (trigger.from === trigger.to ? `I am in ${zone(trigger.from)}` : `I am in ${zone(trigger.from)} to ${zone(trigger.to)}`),
    rise: () => `my heart rate jumps up by ${trigger.by} BPM within ${trigger.within_s} seconds`,
    fall: () => `my heart rate falls by ${trigger.by} BPM within ${trigger.within_s} seconds`,
    record: () => "I reach a new high",
    measuring: () => "I am measuring",
    stopped: () => "I stop measuring",
    every: () => (trigger.minutes === 1 ? "a minute has passed" : `${trigger.minutes} minutes have passed`),
  }[trigger.type]();
  return wait && TRIGGERS[trigger.type].lasts ? `${text} for ${wait} ${wait === 1 ? "second" : "seconds"}` : text;
}

function describeAction(action, widgets) {
  switch (action.type) {
    case "widget":
      return `play “${action.event}” in ${widgets.find(({ id }) => id === action.widget_id)?.name ?? "a deleted widget"}`;
    case "obs_scene":
      return `switch OBS to “${action.scene}”`;
    case "obs_source":
      return `${action.show ? "show" : "hide"} “${action.source}” in OBS`;
    default:
      return URL.canParse(action.url) ? `call ${new URL(action.url).host}` : "open a link";
  }
}

const joined = (parts) => (parts.length > 1 ? `${parts.slice(0, -1).join(", ")} and ${parts.at(-1)}` : parts[0]);

export function automationsPage(main, context, [id], signal) {
  const show = guarded(async () => {
    const [automations, widgets] = await Promise.all([api.get("/automations"), api.get("/widgets")]);
    if (signal.aborted) return;
    const automation = automations.find((candidate) => candidate.id === Number(id));
    if (id === "new" || automation) editor(main, context, automation, widgets, signal);
    else overview(main, context, automations, widgets, signal);
  });
  show();
}

function overview(main, context, automations, widgets, signal) {
  const list = h("ul", { class: "cards automations" });

  function card(automation) {
    const { rule, last_run: run } = automation;
    const enabled = h("input", { type: "checkbox", checked: automation.enabled, "aria-label": `${automation.name} is on` });
    enabled.addEventListener("change", guarded(async () => {
      const { name, device_id, rule } = automation;
      await api.put(`/automations/${automation.id}`, { name, device_id, rule, enabled: enabled.checked });
      toast(enabled.checked ? "Automation is on." : "Automation is off.");
    }));
    const does = (actions) => joined(actions.map((action) => describeAction(action, widgets)));
    const status = automation.active ? "Going on right now" : run ? `Last ran ${ago(Date.now() - run.at)}` : automation.enabled ? "Waiting" : "Off";
    return h(
      "li",
      { class: `card automation ${automation.enabled ? "" : "is-off"}` },
      triggerDrawing(rule.trigger, context.settings.zones),
      h("div", { class: "automation-head" }, h("h2", {}, h("a", { href: `#/automations/${automation.id}` }, automation.name)), enabled),
      h("p", {}, `When ${describeTrigger(rule, context.settings.zones)}${rule.then.length ? `, ${does(rule.then)}` : ""}.`),
      rule.afterwards.length > 0 && h("p", {}, `Afterwards, ${does(rule.afterwards)}.`),
      h("p", { class: `status ${automation.active ? "status-on" : ""}` }, status),
      run?.error && h("p", { class: "problem" }, run.error),
    );
  }

  const paint = () => {
    // Keep the keyboard where it is when a card changes under it.
    const focused = [...list.querySelectorAll("a, input")].indexOf(document.activeElement);
    list.replaceChildren(...automations.map(card));
    if (!automations.length) list.append(h("li", { class: "empty" }, "No automations yet. Pick one of the ideas below, or start from scratch."));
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
      h("h1", {}, "Automations"),
      h("a", { class: "button button-primary", href: "#/automations/new" }, "New automation"),
    ),
    h("p", { class: "intro" }, "When your heart does something, let something else happen: play an animation, switch the scene in OBS or tell another app."),
    list,
    h(
      "section",
      { class: "guides" },
      h("h2", {}, "Ideas to start from"),
      h("div", { class: "row" }, TEMPLATES.slice(1).map(([label], index) =>
        h("a", { class: "button", href: `#/automations/new/${index + 1}` }, label))),
    ),
    obsSettings(),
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
    password.placeholder = obs.has_password ? "Saved" : "";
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
        say(`Connected. Found ${scenes.length} ${scenes.length === 1 ? "scene" : "scenes"}.`);
      } catch (error) {
        say(error.message, true);
      }
    }) },
    h(
      "fieldset",
      {},
      h("legend", {}, "OBS"),
      h("p", { class: "intro" }, "Only needed for scenes and sources. In OBS, open Tools, WebSocket Server Settings, enable the server and copy the password from Show Connect Info."),
      h("div", { class: "pair-fields" }, field("Address", address), field("Password", password)),
      h("div", { class: "row" }, h("button", { class: "button" }, "Save and connect"), result),
    ),
  );
}

function editor(main, context, automation, widgets, signal) {
  const [, name, type, extra, then, afterwards] = TEMPLATES[Number(location.hash.split("/")[3])] ?? TEMPLATES[0];
  const fresh = (kind) => {
    const action = ACTIONS[kind][1]();
    if (kind === "widget") action.widget_id = widgets[0]?.id ?? 0;
    return action;
  };
  const draft = structuredClone(automation) ?? {
    name,
    enabled: true,
    device_id: null,
    rule: { trigger: { type, ...TRIGGERS[type].start }, for_s: 0, cooldown_s: 0, then: then.map(fresh), afterwards: afterwards.map(fresh), ...extra },
  };
  if (!automation && type === "measuring") draft.rule.afterwards[0].show = false;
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
    const kind = select(Object.entries(TRIGGERS).map(([key, { label }]) => [key, label]), trigger.type);
    kind.addEventListener("change", () => {
      rule.trigger = { type: kind.value, ...TRIGGERS[kind.value].start };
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
      between: () => pair(field("From (BPM)", number(trigger, "low", 25, 250)), field("To (BPM)", number(trigger, "high", 25, 250))),
      zone: () => pair(field("From zone", zone("from")), field("To zone", zone("to"))),
      rise: () => pair(field("By (BPM)", number(trigger, "by", 5, 200)), field("Within (seconds)", number(trigger, "within_s", 2, 600))),
      fall: () => pair(field("By (BPM)", number(trigger, "by", 5, 200)), field("Within (seconds)", number(trigger, "within_s", 2, 600))),
      every: () => field("Minutes", number(trigger, "minutes", 1, 1440)),
    }[trigger.type];
    const device = select(
      [["", "Whichever is measuring"], ...context.devices.map((one) => [one.id, one.name])],
      draft.device_id ?? "",
    );
    device.addEventListener("change", () => { draft.device_id = device.value ? Number(device.value) : null; });
    const note = trigger.type === "record" && "The first minute of a session does not count, because nearly everything is a record then.";
    const limits = ["above", "below", "between", "zone"].includes(trigger.type);
    when.replaceChildren(
      h("legend", {}, "When"),
      drawing,
      field("This happens", kind, note || undefined),
      ...[fields?.()].filter(Boolean),
      h(
        "details",
        { open: rule.for_s > 0 || rule.cooldown_s > 0 || draft.device_id !== null },
        h("summary", {}, "More options"),
        h(
          "div",
          { class: "field-group" },
          TRIGGERS[trigger.type].lasts && field("Only after it held for (seconds)", number(rule, "for_s", 0, 3600), limits ? "It ends 3 BPM past the limit, so that a heart rate right at the edge does not switch things on and off." : undefined),
          field("Pause between two runs (seconds)", number(rule, "cooldown_s", 0, 86_400)),
          field("Follow this device", device),
        ),
      ),
    );
  }

  const scenesList = h("datalist", { id: "obs-scenes" });
  const loadScenes = async () => {
    if (scenes) return;
    scenes = [];
    try {
      scenes = await api.get("/obs/scenes");
      scenesList.replaceChildren(...scenes.map((scene) => h("option", { value: scene.name })));
    } catch (error) {
      if (!signal.aborted) toast(`${error.message} You can still type the names.`, "error");
    }
  };

  function actionFields(action, repaint) {
    if (action.type === "widget") {
      if (!widgets.length) return [h("p", { class: "problem" }, "Create a widget first.")];
      const widget = select(widgets.map((one) => [one.id, one.name]), action.widget_id);
      widget.addEventListener("change", () => {
        action.widget_id = Number(widget.value);
        repaint();
      });
      const events = eventsOf(widgets.find((one) => one.id === action.widget_id));
      const names = h("datalist", { id: `events-${action.widget_id}` }, events.map((event) => h("option", { value: event })));
      const event = bind(h("input", { required: true, maxLength: 32, pattern: "[a-z0-9_\\-]+", spellcheck: false, list: names.id }), action, "event");
      return [
        h("div", { class: "pair-fields" }, field("Widget", widget), field("Event name", event)),
        names,
        h("p", { class: "hint" }, events.length
          ? `This widget waits for: ${events.join(", ")}.`
          : "No animation in this widget waits for an event yet. Open the widget, add an animation and set its speed to “When another app triggers it”."),
      ];
    }
    if (action.type === "web") {
      const service = select([["", "Something else"], ...Object.entries(SERVICES).map(([key, [label]]) => [key, label])], "");
      service.addEventListener("change", () => {
        if (!service.value) return;
        const [, url, body] = SERVICES[service.value];
        Object.assign(action, { method: "post", url, body });
        repaint();
      });
      return [
        field("Fill in an example for", service),
        segmented("Method", [["get", "GET"], ["post", "POST"]], action.method, (method) => {
          action.method = method;
          repaint();
        }),
        field("Link", bind(h("input", { type: "url", required: true, maxLength: 4000, spellcheck: false }), action, "url"), PLACEHOLDERS),
        action.method === "post" && field("Content", bind(h("textarea", { class: "code", rows: 3, maxLength: 4000, spellcheck: false }), action, "body"), "JSON is recognized by itself."),
      ];
    }
    loadScenes();
    const scene = bind(h("input", { required: true, maxLength: 200, list: "obs-scenes" }), action, "scene");
    if (action.type === "obs_scene") return [field("Scene", scene, "Reach OBS through the settings at the bottom of the Automations page.")];
    const sources = h("datalist", { id: `sources-${Math.random().toString(36).slice(2)}` });
    const source = bind(h("input", { required: true, maxLength: 200, list: sources.id }), action, "source");
    source.addEventListener("focus", () => {
      const known = scenes?.find((one) => one.name === action.scene)?.sources ?? [];
      sources.replaceChildren(...known.map((value) => h("option", { value })));
    });
    return [
      h("div", { class: "pair-fields" }, field("Scene", scene), field("Source", source)),
      sources,
      segmented("What to do", [["true", "Show"], ["false", "Hide"]], String(action.show), (value) => { action.show = value === "true"; }),
    ];
  }

  function actionList(box, title, intro, actions) {
    const repaint = () => actionList(box, title, intro, actions);
    const add = select([["", "Add something to do"], ...Object.entries(ACTIONS).map(([key, [label]]) => [key, label])], "", { "aria-label": `${title}: add something to do` });
    add.addEventListener("change", () => {
      actions.push(fresh(add.value));
      repaint();
      box.querySelector(".motion:last-of-type :is(input, select)")?.focus();
    });
    const attempt = guarded(async () => {
      if (!box.closest("form").reportValidity()) return;
      const errors = (await api.post("/automations/try", { actions })).filter(Boolean);
      if (errors.length) errors.forEach((error) => toast(error, "error"));
      else toast("That worked.");
    });
    box.replaceChildren(
      h("legend", {}, title),
      ...(intro ? [h("p", { class: "intro" }, intro)] : []),
      ...actions.map((action, index) => h(
        "div",
        { class: "motion", role: "group", "aria-label": ACTIONS[action.type][0] },
        h(
          "div",
          { class: "automation-head" },
          h("h3", {}, ACTIONS[action.type][0]),
          h("button", { type: "button", class: "button button-small button-quiet", onclick: () => {
            actions.splice(index, 1);
            repaint();
          } }, "Remove"),
        ),
        actionFields(action, repaint),
      )),
      h("div", { class: "row" }, actions.length < 10 && add, actions.length > 0 && h("button", { type: "button", class: "button", onclick: attempt }, "Try it now")),
    );
  }

  const thenBox = h("fieldset", {});
  const afterwardsBox = h("fieldset", {});
  function showAfterwards() {
    afterwardsBox.hidden = !TRIGGERS[rule.trigger.type].lasts;
    actionList(afterwardsBox, "Afterwards", "Happens once when it is over, for example to switch back. Also when you stop measuring or turn this automation off.", rule.afterwards);
  }

  const isDirty = () => JSON.stringify(draft) !== saved;
  const save = guarded(async () => {
    const body = structuredClone(draft);
    if (afterwardsBox.hidden) body.rule.afterwards = [];
    if (automation) await api.put(`/automations/${automation.id}`, body);
    else await api.post("/automations", body);
    saved = JSON.stringify(draft);
    toast("Automation saved.");
    location.hash = "#/automations";
  });
  const remove = guarded(async () => {
    const sure = await confirmAction({ title: `Delete ${draft.name}?`, body: "It stops right away. This cannot be undone.", action: "Delete automation" });
    if (!sure) return;
    await api.delete(`/automations/${automation.id}`);
    saved = JSON.stringify(draft);
    location.hash = "#/automations";
  });
  addEventListener("beforeunload", (event) => isDirty() && event.preventDefault(), { signal });

  showWhen();
  draw();
  actionList(thenBox, "Do this", null, rule.then);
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
        h("a", { class: "back", href: "#/automations", "aria-label": "Back to all automations" }, "‹"),
        bind(h("input", { class: "quiet-input title-input", required: true, maxLength: 64, "aria-label": "Name of the automation" }), draft, "name"),
        h("button", { class: "button button-primary" }, "Save"),
      ),
      when,
      thenBox,
      afterwardsBox,
      scenesList,
      automation && h("div", { class: "row" }, h("button", { type: "button", class: "button button-quiet", onclick: remove }, "Delete automation")),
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
