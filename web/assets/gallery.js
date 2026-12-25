// Widgets that other people made.
import { api } from "./api.js";
import { debounce, field, guarded, h, select, toast } from "./dom.js";
import { t } from "./i18n.js";
import { trustMark } from "./online.js";
import { addWidget, packWidget } from "./widget-file.js";
import { feedSample } from "./widgets.js";
import { WidgetView } from "./widget-view.js";

/** Put the pictures of a widget into it, and leave out those from elsewhere: loading them would tell someone. */
function withPictures(resolved, pictures = {}) {
  const own = (url) => (String(pictures[url] ?? "").startsWith("data:image/") ? pictures[url] : "");
  const copy = structuredClone(resolved);
  copy.layout.background.url = own(copy.layout.background.url);
  for (const element of copy.layout.elements) element.url = own(element.url);
  return copy;
}

export function galleryPage(main, context, signal) {
  const views = new Map();
  const files = new Map();
  const search = h("input", { type: "search", placeholder: t("Search"), "aria-label": t("Search the gallery") });
  const list = h("ul", { class: "cards" });
  let offers = [];

  const fileOf = ({ source_id: source, id }) => {
    const path = `/gallery/${source}/${id}`;
    if (!files.has(path)) files.set(path, api.get(path).catch((error) => { files.delete(path); throw error; }));
    return files.get(path);
  };

  async function preview(stage, offer) {
    const say = (text) => stage.replaceChildren(h("p", { class: "thumb-note" }, text));
    if (offer.code) return say(t("Runs code of its own, so there is no preview."));
    try {
      const { config, pictures } = await fileOf(offer);
      // Whatever the gallery says, code of strangers only runs once somebody adds it.
      if (config.mode === "code") return say(t("Runs code of its own, so there is no preview."));
      const resolved = await api.post("/widgets/preview", config);
      if (signal.aborted || !stage.isConnected) return undefined;
      const view = new WidgetView(stage);
      views.set(stage, view);
      view.setWidget({ ...withPictures(resolved, pictures), animate: false, stale_after_s: 86_400, sounds: [] });
      // Some only show up when it gets exciting.
      const isPicky = resolved.layout.elements.some(({ condition }) => condition.kind !== "always");
      feedSample(view, isPicky ? Math.round(context.settings.zones.max_hr * 0.88) : 128, context.settings.zones);
    } catch (error) {
      say(t(error.message));
    }
    return undefined;
  }

  // Each preview is a download, so only get those that somebody looks at.
  const waiting = new Map();
  const observer = new IntersectionObserver((entries) => {
    for (const { target, isIntersecting } of entries) {
      if (!isIntersecting) continue;
      observer.unobserve(target);
      preview(target, waiting.get(target));
      waiting.delete(target);
    }
  }, { rootMargin: "200px" });

  function card(offer) {
    const stage = h("div", { class: "thumb backdrop-dark" });
    waiting.set(stage, offer);
    observer.observe(stage);
    return h(
      "li",
      { class: "card widget-card" },
      stage,
      h("h2", {}, offer.name),
      offer.description && h("p", {}, offer.description),
      h("p", { class: "hint" }, offer.author ? t`By ${offer.author}, from ${offer.source}` : t`From ${offer.source}`),
      offer.trust?.trust_level !== "high" && trustMark(offer.trust),
      h("div", { class: "row" }, h("button", { type: "button", class: "button", onclick: guarded(async () => {
        const widget = await addWidget(await fileOf(offer));
        if (widget) location.hash = `#/widgets/${widget.id}`;
      }) }, t("Add to my widgets"))),
    );
  }

  function clear() {
    views.forEach((view) => view.destroy());
    views.clear();
    waiting.clear();
    observer.disconnect();
  }

  function paint() {
    clear();
    const words = search.value.toLowerCase().split(/\s+/).filter(Boolean);
    const found = offers.filter(({ name, author, description, tags }) => {
      const text = [name, author, description, ...tags].join(" ").toLowerCase();
      return words.every((word) => text.includes(word));
    });
    list.replaceChildren(...found.map(card));
    if (found.length) return;
    list.append(h("li", { class: "empty" }, offers.length
      ? t("No widget matches that.")
      : [t("Nothing here yet. Add a gallery first."), " ", h("a", { href: "#/settings/online" }, t("Choose galleries"))]));
  }

  const load = guarded(async () => {
    offers = await api.get("/gallery");
    if (!signal.aborted) paint();
  });
  search.addEventListener("input", debounce(paint, 150));
  context.addEventListener("online", load, { signal });
  main.append(
    h(
      "div",
      { class: "page-head" },
      h("h1", {}, t("Gallery")),
      h("a", { class: "button button-quiet", href: "#/widgets" }, t("Back to my widgets")),
      h("a", { class: "button", href: "#/settings/online" }, t("Choose galleries")),
    ),
    h("p", { class: "intro" }, t("Widgets that other people made. Add one and change it however you like.")),
    search,
    list,
  );
  load();
  return clear;
}

/** Offer a widget to a gallery that takes them. */
export async function shareWidget(name, config) {
  const galleries = (await api.get("/online")).sources.filter((source) => source.submissions);
  if (!galleries.length) throw new Error(t("None of your galleries takes widgets. You can add others in the settings."));
  const file = await packWidget(name, config, true);

  const to = select(galleries.map(({ id, name }) => [id, name]), galleries[0].id);
  const title = h("input", { value: name, required: true, maxLength: 64 });
  const author = h("input", { maxLength: 40, autocomplete: "nickname" });
  const about = h("textarea", { rows: 3, maxLength: 300 });
  const tags = h("input", { maxLength: 120 });
  const dialog = h(
    "dialog",
    { class: "dialog", onclose: () => dialog.remove() },
    h(
      "form",
      { onsubmit: guarded(async (event) => {
        event.preventDefault();
        const words = tags.value.split(",").map((tag) => tag.trim().toLowerCase()).filter(Boolean).slice(0, 6);
        await api.post(`/gallery/${to.value}`, { ...file, name: title.value.trim(), author: author.value.trim(), description: about.value.trim(), tags: words });
        dialog.close();
        toast(t("Sent. It shows up once the gallery has looked at it."));
      }) },
      h("h2", {}, t("Share this widget")),
      h("p", {}, t("Everyone will be able to see and use it, with its texts, pictures, sounds and code. Your heart rate and your links are not part of it.")),
      field(t("Gallery"), to),
      field(t("Name"), title),
      field(t("Your name (optional)"), author, t("Shown next to the widget. A nickname is fine.")),
      field(t("Description"), about),
      field(t("Tags"), tags, t("Separated by commas, such as calm, horror, minimal.")),
      h(
        "div",
        { class: "row row-end" },
        h("button", { type: "button", class: "button", onclick: () => dialog.close() }, t("Cancel")),
        h("button", { class: "button button-primary" }, t("Share")),
      ),
    ),
  );
  document.body.append(dialog);
  dialog.showModal();
}
