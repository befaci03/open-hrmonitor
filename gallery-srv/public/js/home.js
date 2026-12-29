import { debounce, guarded, h } from "/assets/dom.js";
import { Previews } from "./previews.js";
import { by, call, copyButton, openPage } from "./shell.js";

const fileName = (name) => `${name.replace(/[^\p{L}\p{N} _-]/gu, "").trim() || "widget"}.hrwidget.json`;

openPage("/", (main, { gallery, description, submissions }) => {
  document.title = gallery;
  const previews = new Previews();
  const search = h("input", { type: "search", placeholder: "Search", "aria-label": "Search the widgets" });
  const list = h("ul", { class: "cards" });
  let widgets = [];

  function card(widget) {
    const path = `/widgets/${widget.id}.json`;
    return h(
      "li",
      { class: "card" },
      previews.stage(widget, () => call("GET", path)),
      h("h2", {}, widget.name),
      widget.description && h("p", {}, widget.description),
      h("p", { class: "hint" }, by(widget)),
      widget.code && h("p", { class: "has-code" }, "Contains code that sees your heart rate"),
      widget.tags.length > 0 && h("div", { class: "chips" }, widget.tags.map((tag) => (
        h("button", { type: "button", onclick: () => { search.value = tag; paint(); } }, tag)
      ))),
      h("div", { class: "row" }, h("a", { class: "button button-small", href: path, download: fileName(widget.name) }, "Save as a file")),
    );
  }

  function paint() {
    previews.clear();
    const words = search.value.toLowerCase().split(/\s+/).filter(Boolean);
    const found = widgets.filter(({ name, author, description, tags }) => {
      const text = [name, author, description, ...tags].join(" ").toLowerCase();
      return words.every((word) => text.includes(word));
    });
    list.replaceChildren(...found.map(card));
    if (found.length) return;
    list.append(h("li", { class: "empty" }, widgets.length
      ? "No widget matches that."
      : ["No widgets yet.", submissions && [" Be the first to ", h("a", { href: "/account" }, "share one"), "."]]));
  }

  search.addEventListener("input", debounce(paint, 150));
  main.append(
    h(
      "div",
      { class: "page-head" },
      h("h1", {}, gallery),
      submissions && h("a", { class: "button button-primary", href: "/account" }, "Share a widget"),
    ),
    h("p", { class: "intro", hidden: !description }, description),
    h(
      "div",
      { class: "use-it" },
      h("p", {}, "To get these widgets in Open HR Monitor, add this address in your dashboard under Settings, Online:"),
      h("code", {}, location.origin),
      copyButton(location.origin),
    ),
    search,
    list,
  );
  guarded(async () => {
    ({ widgets } = await call("GET", "/gallery.json"));
    paint();
  })();
  return () => previews.clear();
});
