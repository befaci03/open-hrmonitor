// Galleries of widgets on the internet: how far they can be trusted, and the section in the settings.
import { api } from "./api.js";
import { confirmAction, field, guarded, h, select, toast } from "./dom.js";
import { plural, t } from "./i18n.js";
import { ago } from "./live.js";

const TRUST = {
  high: ["status-on", t("Trustworthy")],
  medium: ["status-on", t("Probably trustworthy")],
  low: ["status-bad", t("Not trustworthy")],
  none: ["status-bad", t("Blocked, no trust at all")],
};

/** How far a gallery can be trusted, in a few words. */
export function trustMark(trust) {
  if (!trust) return h("p", { class: "status status-quiet" }, t("Nobody has checked this gallery"));
  const [look, label] = TRUST[trust.trust_level];
  return h("div", {}, h("p", { class: `status ${look}` }, t`${label}, ${trust.confidence} % sure`), trust.reason && h("p", { class: "hint" }, trust.reason));
}

const WARNINGS = {
  unknown: [
    t("Nobody has checked this gallery"),
    t("Widgets can contain code that sees your heart rate and sends it to someone. Only add this gallery if you know who runs it."),
  ],
  low: [
    t("This gallery is not trustworthy"),
    t("It is on our list of galleries to stay away from. Its widgets may be broken, or made to spy on you. We advise against adding it."),
  ],
};

/** Add a gallery, after a warning unless it is known to be good. Resolves to the new state, or nothing. */
async function addGallery(address) {
  const { url, trust } = await api.post("/online/check", { url: address });
  if (trust?.trust_level === "none") throw new Error([t("This gallery cannot be trusted at all, so it is blocked."), trust.reason].filter(Boolean).join(" "));
  const warning = trust ? WARNINGS[trust.trust_level] : WARNINGS.unknown;
  if (warning) {
    const [title, body] = warning;
    if (!await confirmAction({ title, body: [trust?.reason, body].filter(Boolean).join(" "), action: t("Add it anyway") })) return undefined;
  }
  const state = await api.post("/online/sources", { url });
  toast(t("Gallery added."));
  return state;
}

/** Without automatic sync, a week is recent enough. */
const isFresh = (syncedAt, hours) => Date.now() - syncedAt < (hours ? hours * 2 : 168) * 3_600_000;

function freshness(syncedAt, error, hours) {
  if (error) return h("p", { class: "status status-bad" }, t`Could not be synced. ${t(error)}`);
  if (!syncedAt) return h("p", { class: "status" }, t("Never synced"));
  const when = ago(Math.max(0, Date.now() - syncedAt));
  return isFresh(syncedAt, hours)
    ? h("p", { class: "status status-on" }, t`Up to date, synced ${when}`)
    : h("p", { class: "status status-quiet" }, t`Out of date, synced ${when}`);
}

export function onlineSection(context, signal) {
  const list = h("ul", { class: "sources" });
  const address = h("input", { type: "url", required: true, maxLength: 500, placeholder: "https://", spellcheck: false });
  const sync = h("button", { type: "button", class: "button" }, t("Sync now"));
  const schedule = select(
    [[0, t("Never")], [1, t("Every hour")], [24, t("Every day")], [168, t("Every week")]],
    context.settings.sync_hours,
  );
  if (!schedule.value) schedule.append(h("option", { value: context.settings.sync_hours, selected: true }, plural(context.settings.sync_hours, "Every {0} hour", "Every {0} hours")));
  schedule.addEventListener("change", guarded(async () => {
    await api.put("/settings", { ...context.settings, sync_hours: Number(schedule.value) });
    toast(t("Settings saved."));
  }));

  const row = (name, about, ...parts) => h("li", {}, h("div", {}, h("h3", {}, name), about && h("p", { class: "hint" }, about), ...parts));
  function show(state) {
    if (!state || signal.aborted) return;
    const hours = context.settings.sync_hours;
    list.replaceChildren(
      row(
        t("Known galleries"),
        plural(state.known, "Tells the good ones from the bad ones. {0} entry.", "Tells the good ones from the bad ones. {0} entries."),
        state.known_synced_at || state.known_error
          ? freshness(state.known_synced_at, state.known_error, hours)
          : h("p", { class: "status" }, t("As it came with this version")),
      ),
      ...state.sources.map((source) => {
        const item = row(
          source.name || source.url,
          source.url,
          h("p", { class: "hint" }, plural(source.widgets, "{0} widget", "{0} widgets")),
          trustMark(source.trust),
          freshness(source.synced_at, source.error, hours),
        );
        item.append(h("button", { type: "button", class: "button button-small button-quiet", onclick: guarded(async () => {
          await api.delete(`/online/sources/${source.id}`);
          toast(t("Gallery removed. Widgets that you added stay."));
          await load();
        }) }, t("Remove")));
        return item;
      }),
      ...state.suggestions.map((known) => {
        const item = row(known.url.replace(/^https:\/\//, ""), t("You have not added this one yet."), trustMark(known));
        item.append(h("button", { type: "button", class: "button button-small", onclick: guarded(async () => show(await addGallery(known.url))) }, t("Add")));
        return item;
      }),
    );
  }
  const load = async () => show(await api.get("/online"));

  sync.addEventListener("click", guarded(async () => {
    sync.disabled = true;
    sync.textContent = t("Syncing…");
    try {
      const state = await api.post("/online/sync");
      show(state);
      const failed = state.known_error || state.sources.some((source) => source.error);
      toast(failed ? t("Not everything could be synced.") : t("Everything is up to date."), failed ? "error" : "info");
    } finally {
      sync.disabled = false;
      sync.textContent = t("Sync now");
    }
  }));
  context.addEventListener("online", guarded(load), { signal });
  // Changes how long something counts as up to date.
  context.addEventListener("settings", guarded(load), { signal });
  guarded(load)();

  return h(
    "form",
    { class: "settings", onsubmit: guarded(async (event) => {
      event.preventDefault();
      const state = await addGallery(address.value);
      if (!state) return;
      // Clearing the field alone would mark it as wrong.
      event.target.reset();
      schedule.value = context.settings.sync_hours;
      show(state);
    }) },
    h(
      "fieldset",
      { id: "online" },
      h("legend", {}, t("Online"), " ", h("span", { class: "legend-aside" }, t("services"))),
      h("p", { class: "intro" }, t("Where the widget gallery gets its widgets. Your heart rate is never sent there, and nothing is loaded before you add a gallery or sync.")),
      list,
      h("div", { class: "row" }, sync, h("a", { class: "button button-quiet", href: "#/widgets/gallery" }, t("Open the gallery"))),
      field(t("Sync automatically"), schedule),
      field(t("Add another gallery"), address, t("The web address of a gallery that you trust.")),
      h("div", { class: "row" }, h("button", { class: "button" }, t("Add gallery"))),
    ),
  );
}
