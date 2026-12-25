import { pulseBanner } from "./drawings.js";
import { api } from "./api.js";
import { field, h } from "./dom.js";
import { t } from "./i18n.js";

const setupToken = () => new URLSearchParams(location.hash.slice(1)).get("setup");

export function signInPage(app, { setup_required: setup }, onDone) {
  if (setup && !setupToken()) {
    app.replaceChildren(
      h(
        "main",
        { class: "gate" },
        h("h1", {}, t("Finish the installation")),
        h("p", {}, t("Open the setup link printed in the terminal where the server runs. It proves that this server is yours.")),
      ),
    );
    addEventListener("hashchange", onDone, { once: true });
    return;
  }

  const username = h("input", { name: "username", autocomplete: "username", required: true, maxLength: 64, autofocus: true });
  const password = h("input", {
    name: "password",
    type: "password",
    autocomplete: setup ? "new-password" : "current-password",
    required: true,
    minLength: setup ? 10 : 1,
  });
  const problem = h("p", { class: "problem", role: "alert" });
  const submit = h("button", { class: "button button-primary" }, setup ? t("Create account") : t("Sign in"));

  async function onsubmit(event) {
    event.preventDefault();
    problem.textContent = "";
    submit.disabled = true;
    const body = { username: username.value, password: password.value };
    try {
      if (setup) {
        await api.post("/setup", { ...body, token: setupToken() });
        history.replaceState(null, "", "/");
      } else {
        await api.post("/login", body);
      }
      onDone();
    } catch (error) {
      problem.textContent = error.message;
      submit.disabled = false;
      password.select();
    }
  }

  app.replaceChildren(
    h(
      "main",
      { class: "gate" },
      pulseBanner(),
      h("h1", {}, setup ? t("Create your account") : "Open HR Monitor"),
      setup && h("p", {}, t("This is the only account on this server. Everything stays on your machine.")),
      h(
        "form",
        { onsubmit },
        field(t("Username"), username),
        field(t("Password"), password, setup && t("At least 10 characters. A few random words work well.")),
        problem,
        submit,
      ),
    ),
  );
}
