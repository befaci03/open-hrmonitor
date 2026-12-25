// Shared by both property inspectors. Every control with a name is a setting; the ones marked
// with data-global are stored once for all keys. data-when="field=a|b" hides what does not apply.

const STATUS = {
  missing: "Paste a widget link to get started. You find it on the Widgets page of your dashboard.",
  invalid: "This does not look like a widget link. Copy it from the Widgets page of your dashboard.",
  connecting: "Connecting to your server.",
  online: "Connected.",
  unreachable: "Your server does not answer. Is it running, and is the address right?",
  refused: "This link no longer works. Copy the current one from your dashboard.",
};

const form = document.querySelector("form");
const status = document.getElementById("status");
const controls = [...form.querySelectorAll("[name]")];
let socket;
let context;
let globals = {};

function read(control) {
  if (control.type === "checkbox") return control.checked;
  if (control.type === "number" || control.type === "range") return Number(control.value);
  return control.value;
}

function write(control, value) {
  if (value === undefined || value === null) return;
  if (control.type === "checkbox") control.checked = Boolean(value);
  else control.value = value;
}

function collect(global) {
  const mine = controls.filter((control) => control.hasAttribute("data-global") === global);
  return Object.fromEntries(mine.map((control) => [control.dataset.key ?? control.name, read(control)]));
}

function send(event, payload) {
  if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify({ event, context, payload }));
}

function showRelevant() {
  for (const element of form.querySelectorAll("[data-when]")) {
    element.hidden = !element.dataset.when.split(" ").every((condition) => {
      const [name, values] = condition.split("=");
      return values.split("|").includes(String(read(form.elements[name])));
    });
  }
}

let timer;
form.addEventListener("input", (event) => {
  showRelevant();
  // Half-typed numbers would make the key jump around.
  if (!event.target.checkValidity() || (event.target.type === "number" && event.target.value === "")) return;
  clearTimeout(timer);
  timer = setTimeout(() => {
    // Global settings may hold keys this inspector does not know, so merge instead of replacing.
    if (event.target.hasAttribute("data-global")) send("setGlobalSettings", { ...globals, ...collect(true) });
    else send("setSettings", collect(false));
  }, 150);
});
form.addEventListener("submit", (event) => event.preventDefault());

function connect(port, uuid, registerEvent, _info, actionInfo) {
  context = uuid;
  const { settings } = JSON.parse(actionInfo).payload;
  for (const control of controls) {
    if (!control.hasAttribute("data-global")) write(control, settings[control.name]);
  }
  showRelevant();

  socket = new WebSocket(`ws://127.0.0.1:${port}`);
  socket.onopen = () => {
    socket.send(JSON.stringify({ event: registerEvent, uuid }));
    send("getGlobalSettings");
  };
  socket.onmessage = (message) => {
    const { event, payload } = JSON.parse(message.data);
    if (event === "didReceiveGlobalSettings") {
      globals = payload.settings ?? {};
      for (const control of controls) {
        const editing = control === document.activeElement;
        if (control.hasAttribute("data-global") && !editing) write(control, globals[control.dataset.key]);
      }
    } else if (event === "sendToPropertyInspector" && payload.status) {
      status.dataset.status = payload.status;
      status.textContent = STATUS[payload.status] ?? "";
    }
  };
}

window.connectElgatoStreamDeckSocket = connect;
window.connectOpenActionSocket = connect;
showRelevant();
