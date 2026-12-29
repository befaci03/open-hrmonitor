import { confirmAction, field, guarded, h, segmented, toast } from "/assets/dom.js";
import { Previews } from "./previews.js";
import { by, call, dateOf, openPage } from "./shell.js";

/** What code needs to send something somewhere, or to hide that it does. */
const SUSPICIOUS = [
  /\bfetch\b/g, /\bXMLHttpRequest\b/g, /\bWebSocket\b/g, /\bEventSource\b/g, /\bRTCPeerConnection\b/g, /\bsendBeacon\b/g, /\bimport\s*\(/g,
  /\bnew\s+Image\b/g, /\.src\b/g, /\blocation\b/g, /\bopen\s*\(/g, /\beval\b/g, /\bFunction\b/g, /\batob\b/g, /\bfromCharCode\b/g, /\bpostMessage\b/g,
  /(?:https?|wss?):\/\/[^\s"'`)<>]+/g, /@import\b/g, /\burl\s*\(/g,
];
const suspicionsIn = (code) => [...new Set(SUSPICIOUS.flatMap((pattern) => code.match(pattern) ?? []))].slice(0, 30);

function inside({ config, pictures }) {
  const code = config.mode === "code" ? config.code ?? {} : null;
  const source = code ? ["html", "css", "js"].map((part) => [part.toUpperCase(), String(code[part] ?? "")]) : [["Settings", JSON.stringify(config, null, 2)]];
  const found = code ? suspicionsIn(source.map(([, text]) => text).join("\n")) : [];
  const uploads = Object.values(pictures);
  return h(
    "div",
    { class: "inside" },
    code && h("p", { class: "has-code" }, found.length
      ? `Look closely at: ${found.join(", ")}`
      : "Nothing in here looks like it talks to the internet. That can be hidden, so read it anyway."),
    source.filter(([, text]) => text.trim()).map(([title, text]) => [h("h3", {}, title), h("pre", { tabIndex: 0 }, text)]),
    uploads.length > 0 && [
      h("h3", {}, "Pictures and sounds"),
      h("div", { class: "uploads" }, uploads.map((data) => (data.startsWith("data:image/")
        ? h("img", { src: data, alt: "Picture in this widget" })
        : h("p", { class: "hint" }, `A sound, ${Math.round((data.length * 3) / 4000)} kB`)))),
    ],
  );
}

function gate(main, refresh) {
  const token = h("input", { type: "password", required: true, maxLength: 1000, autocomplete: "current-password" });
  main.append(
    h("h1", {}, "Moderation"),
    h("form", { class: "panel-box", onsubmit: guarded(async (event) => {
      event.preventDefault();
      await call("POST", "/api/admin/session", { token: token.value });
      await refresh();
    }) },
    field("Admin token", token, "You chose it when you set up this gallery. You stay signed in for 12 hours."),
    h("div", { class: "row" }, h("button", { class: "button button-primary" }, "Sign in"))),
  );
}

const TABS = [["waiting", "Waiting"], ["listed", "In the gallery"], ["refused", "Turned down"], ["people", "People"]];
const EMPTY = {
  waiting: "Nothing is waiting for you.",
  listed: "The gallery is empty.",
  refused: "You have not turned down anything.",
  people: "Nobody has an account yet.",
};

function desk(main, refresh) {
  const previews = new Previews();
  const list = h("ul", { class: "reviews" });
  const tabs = h("div");
  let tab = "waiting";
  let widgets = [];
  let people = [];

  /** Runs, then shows how things are now. Signs out when the session is over. */
  const act = (action) => guarded(async () => {
    try {
      await action();
      await load();
    } catch (error) {
      if (error.status === 401) await refresh();
      throw error;
    }
  });
  const button = (label, action, look = "") => h("button", { type: "button", class: `button button-small ${look}`, onclick: act(action) }, label);
  const sure = (title, body, action) => confirmAction({ title, body, action });

  function review(widget) {
    const { id, name, state } = widget;
    const path = `/api/admin/widgets/${id}`;
    let file;
    const load = () => (file ??= call("GET", path).catch((error) => { file = undefined; throw error; }));
    const item = h("li", { class: "review" });
    let isRead = !widget.code;
    const look = h("button", { type: "button", class: "button button-small", onclick: guarded(async () => {
      const open = item.querySelector(".inside");
      if (open) open.remove();
      else item.append(inside(await load()));
      isRead = true;
      look.textContent = open ? "Look inside" : "Close";
    }) }, "Look inside");
    item.append(
      previews.stage(widget, load),
      h(
        "div",
        { class: "review-facts" },
        h("h2", {}, name),
        h("p", { class: "hint" }, `${by(widget)}, ${dateOf(widget.created_at)}`),
        widget.description && h("p", {}, widget.description),
        widget.tags.length > 0 && h("p", { class: "hint" }, widget.tags.join(", ")),
        widget.code && h("p", { class: "has-code" }, "Runs code that sees the heart rate of everyone who adds it. Read all of it, and do not approve what you do not understand."),
        widget.refusal && h("p", {}, `Your reason: ${widget.refusal}`),
        h(
          "div",
          { class: "row" },
          look,
          state !== "listed" && button("Approve", async () => {
            if (!isRead) throw new Error("Look inside first: this widget contains code.");
            await call("POST", `${path}/approve`);
            toast(`${name} is in the gallery.`);
          }, "button-primary"),
          state !== "refused" && button(state === "listed" ? "Take it down" : "Turn down", async () => {
            const reason = h("textarea", { rows: 3, maxLength: 300 });
            const answer = await confirmAction({
              title: `Turn down ${name}?`, body: "Whoever made it sees that, along with your reason.", extra: field("Reason (optional)", reason), action: "Turn down",
            });
            if (answer) await call("POST", `${path}/refuse`, { reason: reason.value });
          }),
          button("Delete", async () => {
            if (await sure(`Delete ${name}?`, "Nothing of it stays, and its maker does not learn why.", "Delete")) await call("DELETE", path);
          }, "button-quiet"),
        ),
      ),
    );
    return item;
  }

  function person({ id, name, blocked, created_at: since, widgets: sent, listed }) {
    const path = `/api/admin/people/${id}`;
    return h(
      "li",
      {},
      h(
        "div",
        {},
        h("h3", {}, name),
        blocked && h("p", { class: "status status-bad" }, "Blocked, none of their widgets are shown"),
        h("p", { class: "hint" }, `Since ${dateOf(since)}. Widgets: ${sent} sent, ${listed} in the gallery.`),
      ),
      h(
        "div",
        { class: "row source-actions" },
        blocked
          ? button("Unblock", () => call("POST", `${path}/unblock`))
          : button("Block", async () => {
            if (await sure(`Block ${name}?`, "They cannot sign in anymore, and their widgets are hidden until you unblock them.", "Block")) await call("POST", `${path}/block`);
          }),
        button("Delete", async () => {
          if (await sure(`Delete ${name}?`, "Their account and all their widgets are gone for good. They can create a new account, so block them if that is a problem.", "Delete")) await call("DELETE", path);
        }, "button-quiet"),
      ),
    );
  }

  function paint() {
    previews.clear();
    const shown = tab === "people" ? people : widgets.filter(({ state }) => state === tab);
    const count = (key) => (key === "people" ? people.length : widgets.filter(({ state }) => state === key).length);
    tabs.replaceChildren(segmented("What to show", TABS.map(([key, label]) => [key, `${label} (${count(key)})`]), tab, (picked) => { tab = picked; paint(); }));
    list.className = tab === "people" ? "sources people" : "reviews";
    list.replaceChildren(...shown.map(tab === "people" ? person : review));
    if (!shown.length) list.append(h("li", { class: "empty" }, EMPTY[tab]));
  }

  async function load() {
    [widgets, people] = await Promise.all([call("GET", "/api/admin/widgets"), call("GET", "/api/admin/people")]);
    if (main.isConnected) paint();
  }

  main.append(
    h(
      "div",
      { class: "page-head" },
      h("h1", {}, "Moderation"),
      h("button", { type: "button", class: "button button-quiet", onclick: guarded(async () => {
        await call("DELETE", "/api/admin/sessions");
        await refresh();
      }) }, "Sign out everywhere"),
      h("button", { type: "button", class: "button", onclick: guarded(async () => {
        await call("DELETE", "/api/admin/session");
        await refresh();
      }) }, "Sign out"),
    ),
    tabs,
    list,
  );
  act(async () => {})();
  return () => previews.clear();
}

openPage("/admin", (main, { admin }, refresh) => (admin ? desk : gate)(main, refresh));
