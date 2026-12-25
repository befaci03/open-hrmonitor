import { api } from "./api.js";
import { CanvasEditor } from "./canvas-editor.js";
import { confirmAction, debounce, field, guarded, h, isLocalPage, segmented, select, toast } from "./dom.js";
import { controls, more } from "./controls.js";
import { t } from "./i18n.js";
import { motionFields } from "./motion-fields.js";
import { backgroundFields, gradientFields } from "./paint-fields.js";
import { pictureFields } from "./pictures.js";
import { soundFields } from "./sound-fields.js";
import { SoundBoard } from "./sounds.js";
import { WidgetView, zoneOf } from "./widget-view.js";
import { exportWidget, importWidget } from "./widget-file.js";
import { galleryPage, shareWidget } from "./gallery.js";

const MODES = [
  ["preset", t("Default")],
  ["custom", t("Custom")],
  ["code", t("Custom with code")],
];

const STYLES = [
  ["pulse", t("Beating heart")],
  ["minimal", t("Number only")],
  ["trace", t("Line chart")],
  ["ring", t("Ring gauge")],
  ["zones", t("Effort zones")],
  ["stats", t("Low, average, high")],
  ["speedo", t("Speedometer")],
  ["filling", t("Heart that fills up")],
  ["counter", t("Rolling digits")],
  ["monitor", t("Hospital monitor")],
  ["ripple", t("Ripples")],
  ["lamps", t("Row of lamps")],
  ["hearts", t("Floating hearts")],
  ["card", t("Card")],
];
/** Looks with a heart that can be replaced and animated. */
const WITH_HEART = ["pulse", "stats", "filling", "card"];

const hookOf = (widget) => `${location.origin}/hook/${widget.hook_token}/`;
const linkOf = (widget) => `${location.origin}/w/${widget.token}`;

export function widgetsPage(main, context, [id], signal) {
  if (id === "gallery") return galleryPage(main, context, signal);
  const cleanups = [];
  const show = guarded(async () => {
    const widgets = await api.get("/widgets");
    if (signal.aborted) return;
    const widget = id && widgets.find((candidate) => candidate.id === Number(id));
    if (widget) cleanups.push(editor(main, context, widget, signal));
    else cleanups.push(...overview(main, context, widgets));
  });
  show();
  return () => cleanups.forEach((cleanup) => cleanup());
}

function overview(main, context, widgets) {
  const views = [];
  const create = guarded(async () => {
    const widget = await api.post("/widgets", { name: t`Widget ${widgets.length + 1}`, device_id: null });
    location.hash = `#/widgets/${widget.id}`;
  });

  const file = h("input", { type: "file", accept: ".json,application/json", hidden: true });
  file.addEventListener("change", guarded(async () => {
    const [picked] = file.files;
    file.value = "";
    const widget = picked && await importWidget(picked);
    if (widget) location.hash = `#/widgets/${widget.id}`;
  }));

  main.append(
    h(
      "div",
      { class: "page-head" },
      h("h1", {}, t("Widgets")),
      file,
      h("a", { class: "button", href: "#/widgets/gallery" }, t("Gallery")),
      h("button", { class: "button", onclick: () => file.click() }, t("Import")),
      h("button", { class: "button button-primary", onclick: create }, t("New widget")),
    ),
    h("p", { class: "intro" }, t("Show your heart rate in OBS, Streamlabs or any browser. Each widget has its own private link.")),
    h(
      "ul",
      { class: "cards" },
      widgets.map((widget) => {
        const stage = h("div", { class: "thumb backdrop-dark" });
        const view = new WidgetView(stage);
        views.push(() => view.destroy());
        api.post("/widgets/preview", widget.config).then((resolved) => {
          view.setWidget({ ...resolved, animate: false, stale_after_s: 86_400 });
          feedSample(view, 128, context.settings.zones);
        }).catch((error) => toast(error.message, "error"));
        return h(
          "li",
          { class: "card widget-card" },
          stage,
          h("h2", {}, h("a", { href: `#/widgets/${widget.id}` }, widget.name)),
          h("div", { class: "row" }, h("a", { class: "button", href: `#/widgets/${widget.id}` }, t("Edit")), copyButton(() => linkOf(widget))),
        );
      }),
      !widgets.length && h("li", { class: "empty" }, t("No widgets yet. Create one and drop its link into OBS.")),
    ),
  );
  return views;
}

function copyButton(text) {
  return h("button", {
    type: "button",
    class: "button",
    onclick: guarded(async () => {
      try {
        await navigator.clipboard.writeText(text());
      } catch {
        // The clipboard API only exists on HTTPS and localhost; plain LAN addresses land here.
        const area = h("textarea", { value: text() });
        document.body.append(area);
        area.select();
        const copied = document.execCommand("copy");
        area.remove();
        if (!copied) throw new Error(t("Copying was blocked. Select the link and copy it by hand."));
      }
      toast(t("Link copied."));
    }),
  }, t("Copy link"));
}

/** Made-up readings around a chosen heart rate, so previews look alive without a watch. */
function sampleReading(bpm, zones) {
  return { bpm, percent: Math.round((bpm / zones.max_hr) * 100), zone: zoneOf(bpm, zones), alert: null, age_ms: 0, hrv: 42, battery: 80, min: Math.max(25, bpm - 41), avg: Math.max(25, bpm - 14), max: bpm + 23 };
}

export function feedSample(view, bpm, zones) {
  view.setRecent(Array.from({ length: 120 }, (_, index) => {
    const age = 119 - index;
    const wobble = Math.sin(age / 6) * 9 + Math.sin(age / 2.3) * 3;
    return { age_ms: age * 1000, bpm: Math.round(bpm + wobble) };
  }));
  view.setReading(sampleReading(bpm, zones));
}

function editor(main, context, widget, signal) {
  const config = structuredClone(widget.config);
  let saved = JSON.stringify([widget.name, widget.device_id, config]);
  let resolved = null;
  let canvasEditor = null;

  // Preview

  const stage = h("div", { class: "stage-view" });
  const codeProblem = h("p", { class: "problem", role: "alert" });
  const board = new SoundBoard();
  let hearing = false;
  const view = new WidgetView(stage, {
    onCodeError: (message) => {
      codeProblem.textContent = t`Your code reported: ${message}`;
    },
    onMoment: (cue, name) => {
      if (!hearing) return;
      const reading = useLive ? context.currentReading() : sampleReading(previewBpm, context.settings.zones);
      board.cue(cue, { bpm: reading?.bpm, percent: reading?.percent, name });
    },
  });
  let previewBpm = 128;
  let useLive = false;

  const slider = h("input", { type: "range", min: 40, max: 220, value: previewBpm, "aria-label": t("Sample heart rate") });
  const sliderValue = h("output", {}, `${previewBpm} BPM`);
  slider.addEventListener("input", () => {
    previewBpm = Number(slider.value);
    sliderValue.textContent = `${previewBpm} BPM`;
    feed();
  });
  const live = h("input", { type: "checkbox" });
  live.addEventListener("change", () => {
    useLive = live.checked;
    slider.disabled = useLive;
    feed();
  });

  const hear = h("input", { type: "checkbox" });
  hear.addEventListener("change", () => {
    hearing = hear.checked;
    board.setSounds(config.sounds);
    if (hearing) board.unlock();
  });

  function feed() {
    if (!useLive) return feedSample(view, previewBpm, context.settings.zones);
    view.setRecent(context.recentPoints());
    const reading = context.currentReading();
    if (reading) view.setReading(reading);
    else view.setIdle();
  }
  // Sample readings would go stale after a while, so keep them coming.
  const clock = setInterval(() => !useLive && view.setReading(sampleReading(previewBpm, context.settings.zones)), 1000);
  for (const type of ["hr", "idle"]) context.addEventListener(type, () => useLive && feed(), { signal });

  let previewTicket = 0;
  const refreshPreview = debounce(async () => {
    const ticket = ++previewTicket;
    try {
      const answer = await api.post("/widgets/preview", config);
      if (ticket !== previewTicket || signal.aborted) return;
      codeProblem.textContent = "";
      showResolved(answer);
    } catch (error) {
      codeProblem.textContent = error.message;
    }
  }, 120);

  function showResolved(answer) {
    const first = !resolved;
    resolved = answer;
    view.setWidget(resolved);
    fitStage();
    if (first) feed();
  }

  function fitStage() {
    const { width, height } = config.mode === "code" ? config.code : resolved.layout;
    frame.style.setProperty("--ratio", `${width} / ${height}`);
    frame.style.setProperty("--ratio-number", width / height);
    size.textContent = config.mode === "code"
      ? t`In OBS, set the browser source to ${width} × ${height}. Your code gets exactly that much room.`
      : t`In OBS, set the browser source to ${width} × ${height}, or any size with the same proportions.`;
  }

  /** The visual editor changes the layout constantly; draw it without asking the server. */
  function layoutChanged(layout) {
    config.layout = layout;
    markDirty();
    if (!resolved) return refreshPreview(); // Someone was faster than the first answer.
    previewTicket++; // An answer that is still on its way knows nothing of this change.
    resolved = { ...resolved, layout, code: null };
    view.setWidget(resolved);
    fitStage();
  }

  // Header

  const name = h("input", { class: "quiet-input title-input", value: widget.name, maxLength: 64, "aria-label": t("Widget name") });
  const saveButton = h("button", { class: "button button-primary", onclick: guarded(save) }, t("Save"));
  const device = select(
    [["", t("Any device")], ...context.devices.map((item) => [item.id, item.name])],
    widget.device_id ?? "",
  );
  name.addEventListener("input", markDirty);
  device.addEventListener("change", markDirty);

  const current = () => JSON.stringify([name.value, device.value ? Number(device.value) : null, config]);
  const isDirty = () => current() !== saved;

  function markDirty() {
    saveButton.disabled = !isDirty();
    saveButton.textContent = saveButton.disabled ? t("Saved") : t("Save");
  }

  async function save() {
    const snapshot = current();
    await api.put(`/widgets/${widget.id}`, { name: name.value, device_id: device.value ? Number(device.value) : null, config });
    saved = snapshot;
    markDirty();
    toast(t("Saved. Open widgets are already up to date."));
  }

  function changed() {
    markDirty();
    refreshPreview();
  }

  // Modes

  const panel = h("div", { class: "panel" });
  const layers = h("div", { class: "layers" });
  const frame = h("div", { class: "stage backdrop-dark" }, stage);
  const size = h("p", { class: "hint" });

  const bar = h("div", { class: "editor-bar" });
  // Only for looking. What gets saved is the background in the panel, and calling both a background
  // made people think that this one was theirs to keep.
  const backdrop = segmented(t("Preview in front of"), [["dark", t("Dark")], ["light", t("Bright")], ["checks", t("Nothing")]], "dark", (picked) => {
    frame.className = `stage backdrop-${picked}`;
  });

  function setMode(mode) {
    config.mode = mode;
    canvasEditor?.destroy();
    canvasEditor = null;
    dropThumbs();
    panel.replaceChildren();
    layers.replaceChildren();
    main.classList.toggle("is-custom", mode === "custom");
    main.classList.toggle("is-code", mode === "code");
    codeProblem.textContent = "";
    view.setGhosts(mode === "custom");
    if (mode === "preset") presetPanel();
    else if (mode === "custom") {
      canvasEditor = new CanvasEditor({ frame, panel, layers, bar, layout: config.layout, onChange: layoutChanged, onTry });
    } else codePanel();
    changed();
  }

  function bind(target, key, input) {
    const read = () => {
      if (input.type === "checkbox") return input.checked;
      return typeof target[key] === "number" ? Number(input.value) : input.value;
    };
    if (input.type === "checkbox") input.checked = target[key];
    else input.value = target[key];
    input.addEventListener("input", () => {
      target[key] = read();
      changed();
    });
    return input;
  }

  const onTry = (name) => view.trigger(name);
  /** Width or height in pixels, where empty means automatic. */
  function side(target, key, automatic) {
    const input = h("input", { type: "number", min: 16, max: 3840, value: target[key] || "", placeholder: automatic ? t("Auto") : "", required: !automatic });
    input.addEventListener("input", () => {
      if (!input.checkValidity()) return;
      target[key] = Math.round(Number(input.value));
      changed();
    });
    return input;
  }
  const sizeFields = (target, automatic) => h("div", { class: "pair-fields" }, field(t("Width"), side(target, "width", automatic)), field(t("Height"), side(target, "height", automatic)));

  const toggle = (target, key) => bind(target, key, h("input", { type: "checkbox" }));

  // Little pictures of all looks in the colors that are set right now.
  let thumbs = [];
  function dropThumbs() {
    for (const [, thumb] of thumbs) thumb.destroy();
    thumbs = [];
  }
  const drawThumbs = debounce(() => {
    for (const [style, thumb] of thumbs) {
      const preset = { ...config.preset, style, width: 0, height: 0 };
      api.post("/widgets/preview", { ...config, mode: "preset", preset }).then((answer) => {
        if (!thumbs.some(([, other]) => other === thumb)) return;
        thumb.setWidget({ ...answer, animate: false, stale_after_s: 86_400 });
        feedSample(thumb, 128, context.settings.zones);
      }).catch(() => {}); // The large preview already says what is wrong.
    }
  }, 500);

  function presetPanel() {
    const { preset } = config;
    const write = (changes) => {
      Object.assign(preset, changes);
      changed();
      drawThumbs();
    };
    const make = controls({ read: () => preset, write });
    const styles = h("div", { class: "style-picker", role: "group", "aria-label": t("Look") });
    const heartFields = h(
      "div",
      { class: "field-group" },
      pictureFields({ label: t("Your own heart picture"), url: preset.heart_image, onPick: (url) => {
        preset.heart_image = url;
        changed();
      } }),
      motionFields({ animations: preset.heart_animations, onTry, onChange: (animations) => {
        preset.heart_animations = animations;
        changed();
      } }),
    );
    const paint = () => {
      heartFields.hidden = !WITH_HEART.includes(preset.style);
      for (const button of styles.children) button.setAttribute("aria-pressed", String(button.dataset.value === preset.style));
    };
    for (const [key, label] of STYLES) {
      const thumb = h("span", { class: "style-thumb backdrop-dark", "aria-hidden": "true" });
      styles.append(h("button", { type: "button", dataset: { value: key }, onclick: () => {
        preset.style = key;
        paint();
        changed();
      } }, thumb, label));
      thumbs.push([key, new WidgetView(thumb)]);
    }
    paint();
    drawThumbs();

    panel.append(
      h("h2", {}, t("Look")),
      styles,
      sizeFields(preset, true),
      heartFields,
      make.text(t("Label"), "label", { maxLength: 32, hint: t("Leave empty to hide it.") }),
      make.color(t("Text color"), "text_color"),
      gradientFields({
        gradient: preset.gradient,
        onChange: (gradient) => write({ gradient }),
        plain: () => make.color(t("Accent color"), "accent_color"),
      }),
      make.toggle(t("Accent follows the effort zone"), "zone_colors"),
      make.toggle(t("Shadow"), "shadow", t("Keeps the text readable over bright scenes.")),
      more(t("Letters"), "letters",
        make.text(t("Font"), "font", { maxLength: 64, pattern: "[\\p{L}\\p{N} _\\-]*", hint: t("Archivo is built in. Other fonts must be installed on the computer that runs OBS.") }),
        make.slider(t("Weight of the number"), "weight", { min: 100, max: 900, step: 10, unit: "" }),
        make.slider(t("Width of the number"), "stretch", { min: 62, max: 125 }),
        make.slider(t("Outline"), "outline", { max: 30 }),
        make.color(t("Outline color"), "outline_color")),
      h("h2", {}, t("Background")),
      backgroundFields({ background: preset.background, onChange: (background) => write({ background }) }),
      h("button", {
        type: "button",
        class: "button",
        onclick: guarded(async () => {
          const start = await api.post("/widgets/preview", config);
          if (config.layout.elements.length && isLayoutTouched()) {
            const sure = await confirmAction({
              title: t("Replace your custom design?"),
              body: t("The Custom tab already holds a design. Starting from this look overwrites it."),
              action: t("Replace it"),
            });
            if (!sure) return;
          }
          config.layout = start.layout;
          modes.pick("custom");
          setMode("custom");
        }),
      }, t("Customize this look")),
    );
  }

  /** Whether the custom layout is anything other than the untouched starting point. */
  function isLayoutTouched() {
    return JSON.stringify(config.layout) !== JSON.stringify(untouchedLayout);
  }

  function codePanel() {
    const { code } = config;
    const area = h("textarea", { class: "code", spellcheck: false, autocapitalize: "off", "aria-label": t("Code") });
    let tab = "html";
    const open = (key) => {
      tab = key;
      area.value = code[key];
      area.setAttribute("aria-label", t`${key.toUpperCase()} code`);
    };
    area.addEventListener("input", () => {
      code[tab] = area.value;
      changed();
    });
    area.addEventListener("keydown", (event) => {
      // Escape first, then Tab, still leaves the field for keyboard users.
      if (event.key === "Escape") area.dataset.leave = "yes";
      else if (event.key === "Tab" && !event.shiftKey && !area.dataset.leave) {
        event.preventDefault();
        area.setRangeText("  ", area.selectionStart, area.selectionEnd, "end");
        area.dispatchEvent(new Event("input"));
      } else delete area.dataset.leave;
    });
    open(tab);

    panel.append(
      h("h2", {}, t("Code")),
      segmented(t("File"), [["html", "HTML"], ["css", "CSS"], ["js", "JavaScript"]], tab, open),
      area,
      codeProblem,
      sizeFields(code, false),
      h(
        "details",
        {},
        h("summary", {}, t("What your code can use")),
        h("dl", { class: "reference" }, [
          ['data-hrm="bpm"', t("Fills the element with a value. Also: min, avg, max, zone, zone_name, percent, hrv, battery.")],
          ["var(--beat)", t("Duration of one heartbeat, for animations. Also: --bpm and --zone-color.")],
          [".zone-1 to .zone-5", t("Classes on the body. Also: .offline, .alert-low and .alert-high.")],
          ["hrm.onReading(fn)", t("Calls your function with each reading.")],
          ["hrm.onOffline(fn)", t("Calls your function when readings stop.")],
          ["hrm.onEvent(fn)", t("Calls your function with the event name when another app opens the trigger link.")],
        ].map(([term, text]) => h("div", {}, h("dt", {}, h("code", {}, term)), h("dd", {}, text)))),
        h("p", {}, t("The code runs in a sandbox. It can load things from the internet but cannot touch your account. Stream Deck keys cannot run it and show the Default look instead.")),
      ),
    );
  }

  const modes = segmented(t("How to design this widget"), MODES, config.mode, setMode);

  // Behaviour and link

  const link = h("input", { class: "link", readOnly: true, value: linkOf(widget), "aria-label": t("Widget link"), onfocus: () => link.select() });
  const hook = h("input", { class: "link", readOnly: true, value: hookOf(widget), "aria-label": t("Trigger link"), onfocus: () => hook.select() });
  const rotate = guarded(async () => {
    const sure = await confirmAction({
      title: t("Create new links?"),
      body: t("The widget link and the trigger link stop working right away, including in OBS. Do this if one leaked on stream."),
      action: t("Create new links"),
    });
    if (!sure) return;
    const { token, hook_token } = await api.post(`/widgets/${widget.id}/rotate`);
    Object.assign(widget, { token, hook_token });
    link.value = linkOf(widget);
    hook.value = hookOf(widget);
    toast(t("New links created. Paste the widget link into OBS."));
  });
  const remove = guarded(async () => {
    const sure = await confirmAction({
      title: t`Delete ${widget.name}?`,
      body: t("Its design is lost and its link stops working."),
      action: t("Delete widget"),
    });
    if (!sure) return;
    await api.delete(`/widgets/${widget.id}`);
    saved = current();
    location.hash = "#/widgets";
  });

  const duplicate = guarded(async () => {
    const copy = await api.post("/widgets", {
      name: `${name.value.slice(0, 57)} (copy)`,
      device_id: device.value ? Number(device.value) : null,
      config,
    });
    location.hash = `#/widgets/${copy.id}`;
    toast(t("This is the copy. It has links of its own."));
  });
  const otherComputer = h("p", { class: "hint", hidden: true });
  if (isLocalPage()) {
    guarded(async () => {
      const { addresses: [address] } = await api.get("/network");
      if (!address) return;
      otherComputer.textContent = t`This link works on this computer. If OBS runs on another one, replace ${location.host} with ${address}.`;
      otherComputer.hidden = false;
    })();
  }

  const sounds = soundFields({ sounds: config.sounds, onChange: (list) => {
    config.sounds = list;
    board.setSounds(list);
    markDirty();
  } });
  const palette = h("datalist", { id: "palette" });
  /** Color pickers offer the colors that are already part of the design. */
  function updatePalette() {
    const used = [...new Set(JSON.stringify([config.layout, config.preset]).match(/#[0-9a-f]{6}/gi) ?? [])];
    palette.replaceChildren(...[...used, ...context.settings.zones.colors].slice(0, 24).map((value) => h("option", { value })));
  }
  panel.addEventListener("change", updatePalette);

  main.append(
    palette,
    h("div", { class: "page-head" }, h("a", { class: "back", href: "#/widgets", "aria-label": t("Back to all widgets") }, "‹"), name, saveButton),
    modes,
    h(
      "div",
      { class: "workspace" },
      layers,
      h(
        "div",
        { class: "stage-column" },
        bar,
        h("div", { class: "stage-room" }, frame),
        h(
          "div",
          { class: "stage-controls" },
          h("div", { class: "sample" }, h("span", { title: t("Only for this preview. Set the real background in the panel.") }, t("Preview on")), backdrop),
          h("label", { class: "sample" }, t("Try it at"), slider, sliderValue),
          h("label", { class: "check" }, live, t("Use live readings")),
          h("label", { class: "check" }, hear, t("Hear the sounds")),
        ),
        size,
      ),
      panel,
    ),
    h(
      "div",
      { class: "widget-foot" },
      h(
        "section",
        {},
        h("h2", {}, t("Add it to your stream")),
        h("p", {}, t("In OBS or Streamlabs, add a Browser source and paste this link. Anyone who has it can see your current heart rate, so do not show it on stream.")),
        h("div", { class: "row" }, link, copyButton(() => link.value)),
        otherComputer,
        h("p", { class: "hint" }, t("For chat bots and text sources, add /bpm.txt or /bpm.json to the link.")),
        h("h2", {}, t("Trigger animations from other apps")),
        h("p", {}, t("Animations set to “When another app triggers it” play whenever something opens this link with their event name at the end, like …/cheer. Streamer.bot, chat bots, home automation or a Stream Deck can all do that. Save the widget first.")),
        h("div", { class: "row" }, hook, copyButton(() => hook.value)),
        h(
          "div",
          { class: "row" },
          h("button", { type: "button", class: "button button-quiet", onclick: duplicate }, t("Duplicate")),
          h("button", { type: "button", class: "button button-quiet", onclick: guarded(() => exportWidget(name.value, config)) }, t("Save to a file")),
          h("button", { type: "button", class: "button button-quiet", onclick: guarded(() => shareWidget(name.value, config)) }, t("Share in a gallery")),
          h("button", { type: "button", class: "button button-quiet", onclick: rotate }, t("Create new links")),
          h("button", { type: "button", class: "button button-quiet", onclick: remove }, t("Delete widget")),
        ),
      ),
      h(
        "section",
        {},
        h("h2", {}, t("Behavior")),
        field(t("Show readings from"), device),
        field(t("Animate"), toggle(config, "animate")),
        field(t("Hide when offline"), toggle(config, "hide_when_offline"), t("When off, dashes are shown instead.")),
        controls({ read: () => config, write: (changes) => {
          Object.assign(config, changes);
          markDirty();
        } }).number(t("Hold back by (seconds)"), "delay_ms", { min: 0, max: 120, scale: 1000, hint: t("Keeps the widget in step with a camera or game that reaches OBS late.") }),
        field(t("Offline after (seconds)"), bind(config, "stale_after_s", h("input", { type: "number", min: 5, max: 86_400 })), t("Raise this for a Galaxy Fit, for example to 3600: its readings arrive late.")),
        h("h2", {}, t("Sounds")),
        h("p", { class: "hint" }, t("Your viewers hear them too, as long as the browser source is not muted in OBS.")),
        sounds,
      ),
    ),
  );

  updatePalette();

  const untouchedLayout = structuredClone(widget.config.layout);
  if (widget.config.mode === "custom") untouchedLayout.width = -1; // Anything saved from there counts as work.

  const warn = (event) => isDirty() && event.preventDefault();
  addEventListener("beforeunload", warn, { signal });
  addEventListener("keydown", (event) => {
    if ((event.ctrlKey || event.metaKey) && event.key === "s") {
      event.preventDefault();
      if (isDirty()) guarded(save)();
    }
  }, { signal });
  context.addEventListener("settings", refreshPreview, { signal });
  setMode(config.mode);

  return () => {
    clearInterval(clock);
    canvasEditor?.destroy();
    dropThumbs();
    view.destroy();
    board.close();
    sounds.close();
    if (isDirty()) toast(t("Unsaved widget changes were dropped."));
  };
}
