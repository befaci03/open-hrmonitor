import { confirmAction, field, guarded, h, segmented, toast } from "/assets/dom.js";
import { SHORTEST, keyOf } from "./password.js";
import { Previews } from "./previews.js";
import { call, copyButton, dateOf, openPage } from "./shell.js";

const MAX_FILE = 100 * 1024 * 1024;

const passwordInput = (autocomplete) => h("input", {
  type: "password", required: true, maxLength: 200, autocomplete, minLength: autocomplete === "new-password" ? SHORTEST : 1,
});
const nameInput = () => h("input", { required: true, maxLength: 24, autocomplete: "username", autocapitalize: "none", spellcheck: false });

/** A form that cannot be sent twice while the browser is busy with a password. */
function form(action, label, ...fields) {
  const button = h("button", { class: "button button-primary" }, label);
  return h("form", { onsubmit: guarded(async (event) => {
    event.preventDefault();
    button.disabled = true;
    try {
      await action(event.target);
    } finally {
      button.disabled = false;
    }
  }) }, fields, h("div", { class: "row" }, button));
}

/** The only way back in without the password, so nobody gets past it by accident. */
function showRecovery(code) {
  return new Promise((resolve) => {
    const dialog = h(
      "dialog",
      { class: "dialog", oncancel: (event) => event.preventDefault(), onclose: () => { dialog.remove(); resolve(); } },
      h(
        "form",
        { method: "dialog" },
        h("h2", {}, "Keep this recovery code"),
        h("p", {}, "It is the only way back in if you forget your password, because we do not ask for your email address. We cannot show it again."),
        h("p", { class: "secret-code" }, code),
        h("div", { class: "row" }, copyButton(code, "Copy the code")),
        field("I have saved it", h("input", { type: "checkbox", required: true })),
        h("div", { class: "row row-end" }, h("button", { class: "button button-primary" }, "Continue")),
      ),
    );
    document.body.append(dialog);
    dialog.showModal();
  });
}

// Signed out

const wantsToConnect = () => location.hash === "#connect";

function entrance(main, { submissions }, refresh) {
  const forms = {
    in() {
      const [name, password] = [nameInput(), passwordInput("current-password")];
      return form(async () => {
        await call("POST", "/api/session", { name: name.value.trim(), password: await keyOf(name.value.trim(), password.value) });
        await refresh();
      }, "Sign in", field("Name", name), field("Password", password));
    },
    up() {
      const [name, password] = [nameInput(), passwordInput("new-password")];
      name.pattern = "[A-Za-z0-9][A-Za-z0-9_\\-]{2,23}";
      return form(
        async () => {
          const { recovery } = await call("POST", "/api/accounts", { name: name.value.trim(), password: await keyOf(name.value.trim(), password.value) });
          await showRecovery(recovery);
          await refresh();
        },
        "Create account",
        field("Name", name, "Shown next to your widgets. 3 to 24 letters, digits, dashes and underscores."),
        field("Password", password, `At least ${SHORTEST} characters. It never leaves your browser.`),
      );
    },
    back() {
      const [name, code, password] = [nameInput(), h("input", { required: true, maxLength: 40, autocomplete: "off", spellcheck: false }), passwordInput("new-password")];
      return form(async () => {
        const { recovery } = await call("POST", "/api/recover", {
          name: name.value.trim(), code: code.value, password: await keyOf(name.value.trim(), password.value),
        });
        await showRecovery(recovery);
        await refresh();
      }, "Set the new password", field("Name", name), field("Recovery code", code, "You got it when you created the account."), field("New password", password));
    },
  };
  const room = h("div");
  const show = (which) => room.replaceChildren(forms[which]());
  const choices = [["in", "Sign in"], submissions && ["up", "Create account"], ["back", "Forgot password"]].filter(Boolean);
  show("in");
  main.append(
    h("h1", {}, "Share your widgets"),
    h("p", { class: "intro" }, submissions
      ? "With an account, you can send in widgets. They show up once somebody has looked at them."
      : "This gallery does not take new widgets at the moment. You can still sign in to manage yours."),
    ...wantsToConnect() ? [h("p", { class: "status status-quiet" }, "Sign in or create an account first. Then enter the code from your dashboard.")] : [],
    h("section", { class: "panel-box" }, segmented("What to do", choices, "in", show), room),
  );
}

// Signed in

const STATES = {
  waiting: ["status-quiet", "Waiting for a look"],
  listed: ["status-on", "In the gallery"],
  refused: ["status-bad", "Turned down"],
};

function publisher(previews, onSent) {
  const picker = h("input", { type: "file", accept: ".json,application/json" });
  const room = h("div");
  picker.addEventListener("change", guarded(async () => {
    room.replaceChildren();
    const [chosen] = picker.files;
    if (!chosen) return;
    const file = chosen.size <= MAX_FILE ? await chosen.text().then(JSON.parse).catch(() => null) : null;
    if (file?.format !== "open-hrmonitor-widget" || typeof file.config !== "object" || !file.config) {
      throw new Error("That is not a widget file. Use one made with “Save to a file”.");
    }
    const texts = (value) => (typeof value === "string" ? value : "");
    const stage = h("div", { class: "thumb backdrop-dark publish-look" });
    const name = h("input", { required: true, maxLength: 64, value: texts(file.name) });
    const about = h("textarea", { rows: 3, maxLength: 300, value: texts(file.description) });
    const tags = h("input", { maxLength: 120, value: (Array.isArray(file.tags) ? file.tags : []).filter((tag) => typeof tag === "string").join(", ") });
    room.replaceChildren(form(
      async () => {
        const words = tags.value.split(",").map((tag) => tag.trim().toLowerCase()).filter(Boolean).slice(0, 6);
        await call("POST", "/widgets", { ...file, name: name.value.trim(), description: about.value.trim(), tags: words });
        picker.value = "";
        room.replaceChildren();
        toast("Sent. It shows up once somebody has looked at it.");
        await onSent();
      },
      "Send it in",
      stage,
      field("Name", name),
      field("Description", about),
      field("Tags", tags, "Separated by commas, such as calm, horror, minimal."),
      h("p", { class: "hint" }, "Everyone will be able to see and use it, with its texts, pictures, sounds and code."),
    ));
    previews.show(stage, file);
  }));
  return h(
    "section",
    { class: "panel-box" },
    h("h2", {}, "Share a widget"),
    h("p", {}, "Open the widget in your dashboard and choose “Share in a gallery”. Or save it to a file there and pick that file here."),
    field("Widget file", picker),
    room,
  );
}

function widgetList(previews, isOurs) {
  const list = h("ul", { class: "sources" });
  const load = async () => {
    const widgets = await call("GET", "/api/mine");
    if (!isOurs()) return;
    list.replaceChildren(...widgets.map((widget) => {
      const [look, label] = STATES[widget.state];
      return h(
        "li",
        {},
        previews.stage(widget, () => call("GET", `/api/mine/${widget.id}`)),
        h(
          "div",
          {},
          h("h3", {}, widget.name),
          h("p", { class: `status ${look}` }, label),
          widget.refusal && h("p", {}, widget.refusal),
          h("p", { class: "hint" }, `Sent on ${dateOf(widget.created_at)}`),
        ),
        h("button", { type: "button", class: "button button-small button-quiet", onclick: guarded(async () => {
          const body = "It disappears from the gallery. People who already added it keep their copy.";
          if (!await confirmAction({ title: `Delete ${widget.name}?`, body, action: "Delete" })) return;
          await call("DELETE", `/api/mine/${widget.id}`);
          await load();
        }) }, "Delete"),
      );
    }));
    if (!widgets.length) list.append(h("li", {}, h("p", { class: "hint" }, "You have not sent in any widgets yet.")));
  };
  return { load, box: h("section", { class: "panel-box" }, h("h2", {}, "My widgets"), list) };
}

function dashboards(isOurs) {
  const list = h("ul", { class: "sources" });
  const code = h("input", { class: "code-input", required: true, maxLength: 12, autocomplete: "off", spellcheck: false, placeholder: "XXXX-XXXX" });
  const load = async () => {
    const all = await call("GET", "/api/dashboards");
    if (!isOurs()) return;
    list.replaceChildren(...all.map(({ id, created_at: since }) => h(
      "li",
      {},
      h("div", {}, h("h3", {}, "Dashboard"), h("p", { class: "hint" }, `Connected on ${dateOf(since)}`)),
      h("button", { type: "button", class: "button button-small button-quiet", onclick: guarded(async () => {
        await call("DELETE", `/api/dashboards/${id}`);
        await load();
      }) }, "Disconnect"),
    )));
  };
  const box = h(
    "section",
    { class: "panel-box", id: "connect" },
    h("h2", {}, "Connect your dashboard"),
    h("p", {}, "Connected dashboards can send in widgets in your name, without your password."),
    form(async (target) => {
      await call("POST", "/api/connect/approve", { code: code.value });
      target.reset();
      toast("Done. Your dashboard notices within a few seconds.");
      setTimeout(guarded(load), 6000);
    }, "Connect", field("Code from your dashboard", code, "Only enter a code that your own dashboard shows you, never one that somebody sent you.")),
    list,
  );
  return { load, box, code };
}

function security(name, refresh) {
  const [current, password] = [passwordInput("current-password"), passwordInput("new-password")];
  const change = form(async (target) => {
    const [before, after] = await Promise.all([keyOf(name, current.value), keyOf(name, password.value)]);
    const { recovery } = await call("PUT", "/api/password", { current: before, password: after });
    target.reset();
    await showRecovery(recovery);
    await refresh();
  }, "Change password", field("Current password", current), field("New password", password, "Signs you out everywhere else, your dashboards too, and gives you a new recovery code."));

  const remove = guarded(async () => {
    const check = passwordInput("current-password");
    const sure = await confirmAction({
      title: "Delete your account?",
      body: "All your widgets disappear from the gallery. This cannot be undone.",
      extra: field("Password", check),
      action: "Delete my account",
    });
    if (!sure) return;
    await call("DELETE", "/api/account", { current: await keyOf(name, check.value) });
    toast("Your account is gone.");
    await refresh();
  });
  return h(
    "section",
    { class: "panel-box" },
    h("h2", {}, "Account"),
    h("details", {}, h("summary", {}, "Change password"), change),
    h("div", { class: "row" }, h("button", { type: "button", class: "button button-quiet", onclick: remove }, "Delete my account")),
  );
}

function overview(main, { account, submissions }, refresh) {
  const previews = new Previews();
  const isOurs = () => main.isConnected;
  const mine = widgetList(previews, isOurs);
  const connected = dashboards(isOurs);
  main.append(
    h("div", { class: "page-head" }, h("h1", {}, `Hello ${account}`), h("button", { type: "button", class: "button", onclick: guarded(async () => {
      await call("DELETE", "/api/session");
      await refresh();
    }) }, "Sign out")),
    submissions ? publisher(previews, mine.load) : h("p", { class: "intro" }, "This gallery does not take new widgets at the moment."),
    mine.box,
    connected.box,
    security(account, refresh),
  );
  guarded(mine.load)();
  guarded(connected.load)();
  if (wantsToConnect()) {
    connected.box.scrollIntoView();
    connected.code.focus();
  }
  return () => previews.clear();
}

openPage("/account", (main, state, refresh) => (state.account ? overview : entrance)(main, state, refresh), "page page-narrow");
