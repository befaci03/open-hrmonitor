import { api } from "./api.js";
import { confirmAction, field, guarded, h, select, toast } from "./dom.js";

const number = (value, min, max, props = {}) => h("input", { type: "number", value, min, max, ...props });
const checkbox = (checked) => h("input", { type: "checkbox", checked });

export function settingsPage(main, context) {
  const settings = structuredClone(context.settings);
  const { zones } = settings;

  const maxHr = number(zones.max_hr, 100, 240, { required: true });
  const zoneNames = zones.names.map((name, index) => h("input", { value: name, maxLength: 24, "aria-label": `Name of zone ${index + 1}` }));
  const zoneColors = zones.colors.map((color, index) => h("input", { type: "color", value: color, "aria-label": `Color of zone ${index + 1}` }));
  const zoneLimits = zones.limits.map((limit, index) => number(limit, 1, 100, { required: true, "aria-label": `Start of zone ${index + 2} in percent` }));
  const zoneStarts = zones.limits.map(() => h("span", { class: "zone-start" }));

  const theme = select([["auto", "Same as my system"], ["light", "Light"], ["dark", "Dark"]], settings.theme);
  const range = select(
    [[5, "5 minutes"], [10, "10 minutes"], [60, "1 hour"], [360, "6 hours"], [1440, "24 hours"], [10080, "7 days"]],
    settings.default_range_minutes,
  );
  const accent = h("input", { type: "color", value: settings.accent || "#cf1f3c" });
  const ownAccent = checkbox(settings.accent !== "");
  accent.addEventListener("input", () => { ownAccent.checked = true; });
  const clock = select([["false", "24 hours"], ["true", "12 hours"]], String(settings.clock_12h));
  const week = select([["false", "Monday"], ["true", "Sunday"]], String(settings.week_starts_sunday));
  const sessionBreak = number(settings.session_break_minutes, 1, 240, { required: true });
  const smoothing = number(settings.smoothing, 1, 30, { required: true });
  const preferred = select(
    [["", "Whichever is measuring"], ...context.devices.map((device) => [device.id, device.name])],
    settings.preferred_device ?? "",
  );
  const alertLow = number(settings.alert_low || "", 25, 250, { placeholder: "Off" });
  const alertHigh = number(settings.alert_high || "", 25, 250, { placeholder: "Off" });
  const alertSound = checkbox(settings.alert_sound);
  const record = checkbox(settings.record_history);
  const retention = number(settings.retention_days, 0, 3650, { required: true });

  const showStarts = () => zoneStarts.forEach((start, index) => {
    start.textContent = `from ${Math.ceil((maxHr.value * zoneLimits[index].value) / 100)} BPM`;
  });
  for (const input of [maxHr, ...zoneLimits]) input.addEventListener("input", showStarts);
  showStarts();

  const save = guarded(async () => {
    const days = Number(retention.value);
    const before = context.settings.retention_days;
    if (days > 0 && (before === 0 || days < before)) {
      const sure = await confirmAction({
        title: "Delete older readings?",
        body: `Readings older than ${days} ${days === 1 ? "day" : "days"} will be deleted within the hour. This cannot be undone.`,
        action: "Save and delete",
      });
      if (!sure) return;
    }
    await api.put("/settings", {
      zones: {
        max_hr: Number(maxHr.value),
        limits: zoneLimits.map((input) => Number(input.value)),
        colors: zoneColors.map((input) => input.value),
        names: zoneNames.map((input) => input.value),
      },
      theme: theme.value,
      default_range_minutes: Number(range.value),
      accent: ownAccent.checked ? accent.value : "",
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
    toast("Settings saved.");
  });

  const clearHistory = guarded(async () => {
    const sure = await confirmAction({
      title: "Delete all history?",
      body: "Every recorded reading is removed from this server. Devices and widgets stay.",
      action: "Delete history",
    });
    if (!sure) return;
    await api.delete("/history");
    toast("History deleted.");
  });

  main.append(
    h("h1", {}, "Settings"),
    h(
      "form",
      { class: "settings", onsubmit: (event) => {
        event.preventDefault();
        save();
      } },
      section(
        "Effort zones",
        "Used for colors and names on the dashboard, in widgets and on your Stream Deck.",
        field("Maximum heart rate", maxHr, "A common estimate is 220 minus your age."),
        h(
          "div",
          { class: "zone-table" },
          zoneNames.map((name, index) => h(
            "div",
            { class: "zone-row" },
            zoneColors[index],
            name,
            index === 0
              ? h("span", { class: "zone-start" }, "below that")
              : h("span", { class: "zone-limit" }, zoneLimits[index - 1], "%", zoneStarts[index - 1]),
          )).reverse(),
        ),
      ),
      section(
        "Display",
        null,
        field("Theme", theme),
        field("Use a color of my own", ownAccent),
        field("Color of the dashboard", accent),
        field("Clock", clock),
        field("Weeks start on", week),
        field("Chart opens with", range),
        field("Preferred device", preferred, "Wins when several devices measure at the same time."),
        field("Smoothing", smoothing, "Shows the average of this many readings. 1 shows each reading as it is."),
      ),
      section(
        "Alerts",
        "Shown on the dashboard, in widgets and on your Stream Deck. This is not a medical device.",
        field("Alert below (BPM)", alertLow),
        field("Alert above (BPM)", alertHigh),
        field("Play a sound on the dashboard", alertSound),
      ),
      section(
        "History",
        null,
        field("Record readings", record, "When off, readings are shown live and then forgotten."),
        field("Keep readings for (days)", retention, "0 keeps them forever."),
        field("New session after a break of (minutes)", sessionBreak, "Lowest, average and highest start over with each session."),
        h(
          "div",
          { class: "row" },
          h("a", { class: "button", href: "/api/export.csv", download: "" }, "Download as CSV"),
          h("button", { type: "button", class: "button button-quiet", onclick: clearHistory }, "Delete all history"),
        ),
      ),
      h("div", { class: "save-bar" }, h("button", { class: "button button-primary" }, "Save settings")),
    ),
    account(),
  );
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
      toast("Password changed. Other browsers were signed out.");
    }) },
    section(
      "Account",
      null,
      field("Current password", current),
      field("New password", next, "At least 10 characters. A few random words work well."),
      h(
        "div",
        { class: "row" },
        h("button", { class: "button" }, "Change password"),
        // The server closes the live connection, which leads back to the sign-in page.
        h("button", { type: "button", class: "button button-quiet", onclick: guarded(() => api.post("/logout")) }, "Sign out"),
        h("button", { type: "button", class: "button button-quiet", onclick: guarded(endOthers) }, "Sign out other browsers"),
      ),
    ),
  );
  return form;
}

async function endOthers() {
  await api.post("/sessions/end-others");
  toast("Other browsers were signed out.");
}
