import { api } from "./api.js";
import { confirmAction, field, guarded, h, select, toast } from "./dom.js";
import { LANGUAGES, plural, t } from "./i18n.js";
import { onlineSection } from "./online.js";

const number = (value, min, max, props = {}) => h("input", { type: "number", value, min, max, ...props });
const checkbox = (checked) => h("input", { type: "checkbox", checked });

export function settingsPage(main, context, [part], signal) {
  const settings = structuredClone(context.settings);
  const { zones } = settings;

  const maxHr = number(zones.max_hr, 100, 240, { required: true });
  const zoneNames = zones.names.map((name, index) => h("input", { value: name, maxLength: 24, "aria-label": t`Name of zone ${index + 1}` }));
  const zoneColors = zones.colors.map((color, index) => h("input", { type: "color", value: color, "aria-label": t`Color of zone ${index + 1}` }));
  const zoneLimits = zones.limits.map((limit, index) => number(limit, 1, 100, { required: true, "aria-label": t`Start of zone ${index + 2} in percent` }));
  const zoneStarts = zones.limits.map(() => h("span", { class: "zone-start" }));

  const theme = select([["auto", t("Same as my system")], ["light", t("Light")], ["dark", t("Dark")]], settings.theme);
  const range = select(
    [[5, t("5 minutes")], [10, t("10 minutes")], [60, t("1 hour")], [360, t("6 hours")], [1440, t("24 hours")], [10080, t("7 days")]],
    settings.default_range_minutes,
  );
  const accent = h("input", { type: "color", value: settings.accent || "#cf1f3c" });
  const ownAccent = checkbox(settings.accent !== "");
  accent.addEventListener("input", () => { ownAccent.checked = true; });
  const language = select(LANGUAGES, settings.language);
  const clock = select([["false", t("24 hours")], ["true", t("12 hours")]], String(settings.clock_12h));
  const week = select([["false", t("Monday")], ["true", t("Sunday")]], String(settings.week_starts_sunday));
  const sessionBreak = number(settings.session_break_minutes, 1, 240, { required: true });
  const smoothing = number(settings.smoothing, 1, 30, { required: true });
  const preferred = select(
    [["", t("Whichever is measuring")], ...context.devices.map((device) => [device.id, device.name])],
    settings.preferred_device ?? "",
  );
  const alertLow = number(settings.alert_low || "", 25, 250, { placeholder: t("Off") });
  const alertHigh = number(settings.alert_high || "", 25, 250, { placeholder: t("Off") });
  const alertSound = checkbox(settings.alert_sound);
  const record = checkbox(settings.record_history);
  const retention = number(settings.retention_days, 0, 3650, { required: true });

  const showStarts = () => zoneStarts.forEach((start, index) => {
    start.textContent = t`from ${Math.ceil((maxHr.value * zoneLimits[index].value) / 100)} BPM`;
  });
  for (const input of [maxHr, ...zoneLimits]) input.addEventListener("input", showStarts);
  showStarts();

  const save = guarded(async () => {
    const days = Number(retention.value);
    const before = context.settings.retention_days;
    if (days > 0 && (before === 0 || days < before)) {
      const sure = await confirmAction({
        title: t("Delete older readings?"),
        body: plural(days, "Readings older than {0} day will be deleted within the hour. This cannot be undone.", "Readings older than {0} days will be deleted within the hour. This cannot be undone."),
        action: t("Save and delete"),
      });
      if (!sure) return;
    }
    await api.put("/settings", {
      ...context.settings,
      zones: {
        max_hr: Number(maxHr.value),
        limits: zoneLimits.map((input) => Number(input.value)),
        colors: zoneColors.map((input) => input.value),
        names: zoneNames.map((input) => input.value),
      },
      theme: theme.value,
      default_range_minutes: Number(range.value),
      accent: ownAccent.checked ? accent.value : "",
      language: language.value,
      clock_12h: clock.value === "true",
      week_starts_sunday: week.value === "true",
      session_break_minutes: Number(sessionBreak.value),
      smoothing: Number(smoothing.value),
      preferred_device: preferred.value ? Number(preferred.value) : null,
      alert_low: Number(alertLow.value),
      alert_high: Number(alertHigh.value),
      alert_sound: alertSound.checked,
      record_history: record.checked,
      retention_days: Number(retention.value),
    });
    toast(t("Settings saved."));
  });

  const clearHistory = guarded(async () => {
    const sure = await confirmAction({
      title: t("Delete all history?"),
      body: t("Every recorded reading is removed from this server. Devices and widgets stay."),
      action: t("Delete history"),
    });
    if (!sure) return;
    await api.delete("/history");
    toast(t("History deleted."));
  });

  main.append(
    h("h1", {}, t("Settings")),
    h(
      "form",
      { class: "settings", onsubmit: (event) => {
        event.preventDefault();
        save();
      } },
      section(
        t("Effort zones"),
        t("Used for colors and names on the dashboard, in widgets and on your Stream Deck."),
        field(t("Maximum heart rate"), maxHr, t("A common estimate is 220 minus your age.")),
        h(
          "div",
          { class: "zone-table" },
          zoneNames.map((name, index) => h(
            "div",
            { class: "zone-row" },
            zoneColors[index],
            name,
            index === 0
              ? h("span", { class: "zone-start" }, t("below that"))
              : h("span", { class: "zone-limit" }, zoneLimits[index - 1], "%", zoneStarts[index - 1]),
          )).reverse(),
        ),
      ),
      section(
        t("Display"),
        null,
        field(t("Language"), language),
        field(t("Theme"), theme),
        field(t("Use a color of my own"), ownAccent),
        field(t("Color of the dashboard"), accent),
        field(t("Clock"), clock),
        field(t("Weeks start on"), week),
        field(t("Chart opens with"), range),
        field(t("Preferred device"), preferred, t("Wins when several devices measure at the same time.")),
        field(t("Smoothing"), smoothing, t("Shows the average of this many readings. 1 shows each reading as it is.")),
      ),
      section(
        t("Alerts"),
        t("Shown on the dashboard, in widgets and on your Stream Deck. This is not a medical device."),
        field(t("Alert below (BPM)"), alertLow),
        field(t("Alert above (BPM)"), alertHigh),
        field(t("Play a sound on the dashboard"), alertSound),
      ),
      section(
        t("History"),
        null,
        field(t("Record readings"), record, t("When off, readings are shown live and then forgotten.")),
        field(t("Keep readings for (days)"), retention, t("0 keeps them forever.")),
        field(t("New session after a break of (minutes)"), sessionBreak, t("Lowest, average and highest start over with each session.")),
        h(
          "div",
          { class: "row" },
          h("a", { class: "button", href: "/api/export.csv", download: "" }, t("Download as CSV")),
          h("button", { type: "button", class: "button button-quiet", onclick: clearHistory }, t("Delete all history")),
        ),
      ),
      h("div", { class: "save-bar" }, h("button", { class: "button button-primary" }, t("Save settings"))),
    ),
    onlineSection(context, signal),
    account(),
  );
  if (part) document.getElementById(part)?.scrollIntoView();
}

function section(title, intro, ...fields) {
  return h("fieldset", {}, h("legend", {}, title), intro && h("p", { class: "intro" }, intro), ...fields);
}

function account() {
  const current = h("input", { type: "password", autocomplete: "current-password", required: true });
  const next = h("input", { type: "password", autocomplete: "new-password", required: true, minLength: 10 });
  const form = h(
    "form",
    { class: "settings", onsubmit: guarded(async (event) => {
      event.preventDefault();
      await api.post("/password", { current: current.value, new: next.value });
      form.reset();
      toast(t("Password changed. Other browsers were signed out."));
    }) },
    section(
      t("Account"),
      null,
      field(t("Current password"), current),
      field(t("New password"), next, t("At least 10 characters. A few random words work well.")),
      h(
        "div",
        { class: "row" },
        h("button", { class: "button" }, t("Change password")),
        // The server closes the live connection, which leads back to the sign-in page.
        h("button", { type: "button", class: "button button-quiet", onclick: guarded(() => api.post("/logout")) }, t("Sign out")),
        h("button", { type: "button", class: "button button-quiet", onclick: guarded(endOthers) }, t("Sign out other browsers")),
      ),
    ),
  );
  return form;
}

async function endOthers() {
  await api.post("/sessions/end-others");
  toast(t("Other browsers were signed out."));
}
