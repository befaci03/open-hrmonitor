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

const hostOf = (url) => new URL(url).host;

/** How far a gallery can be trusted, in a few words. Praise from a list that is not ours does not look like ours. */
export function trustMark(trust, otherList) {
  if (!trust) return h("p", { class: "status status-quiet" }, t("Nobody has checked this gallery"));
  let [look, label] = TRUST[trust.trust_level];
  if (otherList) {
    if (look === "status-on") look = "status-quiet";
    label = t`${hostOf(otherList)} says: ${label}`;
  }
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

/** Add a gallery, after a warning unless we know it to be good. Resolves to the new state, or nothing. */
async function addGallery(address) {
  const { url, trust, other_list: otherList } = await api.post("/online/check", { url: address });
  if (trust?.trust_level === "none") throw new Error([t("This gallery cannot be trusted at all, so it is blocked."), trust.reason].filter(Boolean).join(" "));
  const vouched = otherList && [
    t("We do not know whether this gallery is good"),
    t`${hostOf(otherList)} says so, because you use the list from there. Widgets can contain code that sees your heart rate and sends it to someone. Only add this gallery if you know who runs it.`,
  ];
  const warning = trust ? WARNINGS[trust.trust_level] ?? vouched : WARNINGS.unknown;
  if (warning) {
    const [title, body] = warning;
    if (!await confirmAction({ title, body: [trust?.reason, body].filter(Boolean).join(" "), action: t("Add it anyway") })) return undefined;
  }
  const state = await api.post("/online/sources", { url });
  toast(t("Gallery added."));
  return state;
}

/** Let somebody else decide which galleries are good. Resolves to the new state, or nothing. */
async function changeList(current) {
  const address = h("input", { type: "url", required: true, maxLength: 500, placeholder: "https://", spellcheck: false, value: current ?? "" });
  const sure = await confirmAction({
    title: t("Danger: this switches off our protection"),
    body: t("Our list tells you which galleries are trustworthy and blocks the harmful ones. With another list, whoever runs it decides that for you."),
    risks: [
      t("Galleries that we block can be added again."),
      t("A harmful gallery can be shown as trustworthy. Its widgets can contain code that sees your heart rate and sends it to someone."),
      t("If somebody told you to paste an address here, they probably want to trick you."),
    ],
    extra: field(t("Address of the other list"), address),
    promise: t("I know who runs this list, and I trust them"),
    action: t("Use this list"),
  });
  if (!sure) return undefined;
  const state = await api.put("/online/list", { url: address.value });
  toast(state.other_list ? t("The other list is in use.") : t("Our list is in use."));
  return state;
}

/**
 * Connect an account on a gallery. Its owner confirms a code on the website of the gallery, so no password is
 * typed in here. Resolves to the name of the account, or nothing.
 */
export async function connectAccount({ id, name }) {
  const path = `/online/sources/${id}/account`;
  const { code, secret, url } = await api.post(path);
  return new Promise((resolve) => {
    let account;
    let timer;
    const problem = h("p", { class: "problem", role: "alert" });
    const dialog = h(
      "dialog",
      { class: "dialog", onclose: () => { clearTimeout(timer); dialog.remove(); resolve(account); } },
      h(
        "form",
        { method: "dialog" },
        h("h2", {}, t`Sign in to ${name}`),
        h("p", {}, t("Open the website of the gallery, sign in or create an account there, and enter this code:")),
        h("p", { class: "connect-code" }, code),
        h("a", { class: "button button-primary", href: url, target: "_blank", rel: "noreferrer" }, t("Open the website")),
        h("p", { class: "hint", role: "status" }, t("This window closes by itself once you are done. The code works for ten minutes.")),
        problem,
        h("div", { class: "row row-end" }, h("button", { class: "button" }, t("Cancel"))),
      ),
    );
    const ask = async () => {
      try {
        ({ account } = await api.put(path, { secret }));
        if (account) {
          toast(t`Signed in as ${account}.`);
          dialog.close();
        }
      } catch (error) {
        problem.textContent = error.message;
        return;
      }
      if (dialog.open) timer = setTimeout(ask, 3000);
    };
    document.body.append(dialog);
    dialog.showModal();
    timer = setTimeout(ask, 3000);
  });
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
    const known = row(
      t("Known galleries"),
      plural(state.known, "Tells the good ones from the bad ones. {0} entry.", "Tells the good ones from the bad ones. {0} entries."),
      state.known_synced_at || state.known_error
        ? freshness(state.known_synced_at, state.known_error, hours)
        : h("p", { class: "status" }, t("As it came with this version")),
      state.other_list && h("p", { class: "severe" }, t`This is not our list. ${hostOf(state.other_list)} decides which galleries count as trustworthy, and those that we block may be allowed.`),
      state.other_list && h("p", { class: "hint" }, state.other_list),
    );
    known.append(h(
      "div",
      { class: "source-actions" },
      state.other_list && h("button", { type: "button", class: "button button-small", onclick: guarded(async () => {
        show(await api.put("/online/list", { url: null }));
        toast(t("Our list is in use."));
      }) }, t("Use our list again")),
      h("button", { type: "button", class: "button button-small button-quiet", onclick: guarded(async () => show(await changeList(state.other_list))) }, t("Change")),
    ));
    list.replaceChildren(
      known,
      ...state.sources.map((source) => {
        const item = row(
          source.name || source.url,
          source.url,
          h("p", { class: "hint" }, plural(source.widgets, "{0} widget", "{0} widgets")),
          trustMark(source.trust, state.other_list),
          freshness(source.synced_at, source.error, hours),
          source.account && h("p", { class: "hint" }, t`Signed in as ${source.account}`),
        );
        const action = (label, look, run) => h("button", { type: "button", class: `button button-small ${look}`, onclick: guarded(async () => {
          await run();
          await load();
        }) }, label);
        item.append(h(
          "div",
          { class: "source-actions" },
          source.accounts && !source.account && action(t("Sign in"), "", () => connectAccount(source)),
          source.account && action(t("Sign out"), "button-quiet", () => api.delete(`/online/sources/${source.id}/account`)),
          action(t("Remove"), "button-quiet", async () => {
            await api.delete(`/online/sources/${source.id}`);
            toast(t("Gallery removed. Widgets that you added stay."));
          }),
        ));
        return item;
      }),
      ...state.suggestions.map((known) => {
        const item = row(known.url.replace(/^https:\/\//, ""), t("You have not added this one yet."), trustMark(known, state.other_list));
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
