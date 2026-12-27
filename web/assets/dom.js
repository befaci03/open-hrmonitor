import { t } from "./i18n.js";

/**
 * Create an element. `on*` props become listeners, `dataset` is merged, everything else is a
 * property when the element has one and an attribute when it does not.
 * Children are inserted as text or nodes, never as markup.
 */
export function h(tag, props = {}, ...children) {
  const element = document.createElement(tag);
  for (const [key, value] of Object.entries(props ?? {})) {
    if (value === undefined || value === null || value === false) continue;
    if (key.startsWith("on")) element.addEventListener(key.slice(2).toLowerCase(), value);
    else if (key === "class") element.className = value;
    else if (key === "dataset") Object.assign(element.dataset, value);
    else if (key in element && key !== "list" && key !== "form") element[key] = value;
    else element.setAttribute(key, value === true ? "" : value);
  }
  element.append(...children.flat(Infinity).filter((child) => child !== null && child !== undefined && child !== false));
  return element;
}

let fieldCount = 0;

/** A labelled form control, with an optional hint below it. */
export function field(label, control, hint) {
  control.id ||= `field-${++fieldCount}`;
  const note = hint && h("small", { id: `${control.id}-hint` }, hint);
  if (note) control.setAttribute("aria-describedby", note.id);
  const toggle = control.type === "checkbox";
  return h(
    "div",
    { class: toggle ? "field field-toggle" : "field" },
    h("label", { htmlFor: control.id }, label),
    control,
    note,
  );
}

export function select(options, value, props = {}) {
  const element = h(
    "select",
    props,
    options.map(([key, label]) => h("option", { value: key }, label)),
  );
  element.value = value;
  return element;
}

/** A row of mutually exclusive buttons. */
export function segmented(label, options, value, onPick) {
  const group = h("div", { class: "segmented", role: "group", "aria-label": label });
  const paint = (picked) => {
    for (const button of group.children) {
      button.setAttribute("aria-pressed", String(button.dataset.value === String(picked)));
    }
  };
  for (const [key, text] of options) {
    group.append(
      h("button", {
        type: "button",
        dataset: { value: key },
        onclick: () => {
          paint(key);
          onPick(key);
        },
      }, text),
    );
  }
  paint(value);
  group.pick = paint;
  return group;
}

const toasts = h("div", { class: "toasts", role: "status" });

export function toast(message, kind = "info") {
  if (!toasts.isConnected) document.body.append(toasts);
  // Saying the same thing twice, or more than fits, only gets in the way.
  for (const old of [...toasts.children].filter((other, index, all) => other.textContent === message || index < all.length - 2)) old.remove();
  const note = h("p", { class: `toast toast-${kind}` }, message);
  toasts.append(note);
  setTimeout(() => note.remove(), kind === "error" ? 7000 : 3500);
}

/**
 * Ask before doing something that cannot be undone. Resolves to true or false. For what can really go wrong,
 * `risks` lists what that is, and `promise` has to be ticked first. `extra` is for controls of your own.
 */
export function confirmAction({ title, body, action, risks, promise, extra }) {
  return new Promise((resolve) => {
    const dialog = h(
      "dialog",
      { class: risks ? "dialog dialog-severe" : "dialog", onclose: () => {
        resolve(dialog.returnValue === "yes");
        dialog.remove();
      } },
      h(
        "form",
        { method: "dialog" },
        h("h2", {}, title),
        h("p", {}, body),
        risks && h("ul", {}, risks.map((risk) => h("li", {}, risk))),
        extra,
        promise && field(promise, h("input", { type: "checkbox", required: true })),
        h(
          "div",
          { class: "row row-end" },
          h("button", { class: "button", value: "no", autofocus: true, formNoValidate: true }, t("Cancel")),
          h("button", { class: "button button-danger", value: "yes" }, action),
        ),
      ),
    );
    document.body.append(dialog);
    dialog.showModal();
  });
}

/** Whether the dashboard was opened on the computer that runs the server. */
export const isLocalPage = () => ["localhost", "127.0.0.1", "[::1]"].includes(location.hostname);

/** Wrap an async action so that its failure ends up on screen. */
export function guarded(action) {
  return async (...args) => {
    try {
      return await action(...args);
    } catch (error) {
      toast(error.message, "error");
    }
  };
}

export function debounce(action, delay) {
  let timer;
  return (...args) => {
    clearTimeout(timer);
    timer = setTimeout(() => action(...args), delay);
  };
}
