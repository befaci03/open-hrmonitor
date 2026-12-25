// Runs inside the sandboxed frame of hand-written widgets and provides the `hrm` object.
(() => {
  const readingHandlers = [];
  const offlineHandlers = [];
  const eventHandlers = [];
  const tell = (message) => parent.postMessage(message, "*");

  window.hrm = {
    /** Latest reading, or null when offline. */
    reading: null,
    onReading(handler) {
      readingHandlers.push(handler);
      if (hrm.reading) handler(hrm.reading);
    },
    onOffline(handler) {
      offlineHandlers.push(handler);
      if (!hrm.reading) handler();
    },
    /** Another app called the trigger link. The handler gets the name of the event. */
    onEvent(handler) {
      eventHandlers.push(handler);
    },
  };

  addEventListener("error", (event) => tell({ type: "error", message: event.message }));
  addEventListener("unhandledrejection", (event) => tell({ type: "error", message: String(event.reason) }));

  function run(handlers, ...args) {
    for (const handler of handlers) {
      try {
        handler(...args);
      } catch (error) {
        tell({ type: "error", message: String(error) });
      }
    }
  }

  function show(reading) {
    const wasOnline = Boolean(hrm.reading);
    hrm.reading = reading;
    const { classList, style } = document.body;
    for (let zone = 1; zone <= 5; zone++) classList.toggle(`zone-${zone}`, reading?.zone === zone);
    classList.toggle("offline", !reading);
    classList.toggle("alert-low", reading?.alert === "low");
    classList.toggle("alert-high", reading?.alert === "high");
    if (reading) {
      style.setProperty("--bpm", reading.bpm);
      style.setProperty("--beat", `${60 / reading.bpm}s`);
      style.setProperty("--zone-color", reading.zone_color);
    }
    for (const element of document.querySelectorAll("[data-hrm]")) {
      element.textContent = reading?.[element.dataset.hrm] ?? "--";
    }
    if (reading) run(readingHandlers, reading);
    else if (wasOnline) run(offlineHandlers);
  }

  function load({ html, css, js }) {
    const style = document.createElement("style");
    style.textContent = css;
    document.head.append(style);
    document.body.innerHTML = html;
    show(null);
    const script = document.createElement("script");
    script.textContent = js;
    document.body.append(script);
  }

  addEventListener("message", (event) => {
    if (event.source !== parent) return;
    if (event.data.type === "load") load(event.data.code);
    else if (event.data.type === "reading") show(event.data.reading);
    else if (event.data.type === "event") run(eventHandlers, event.data.name);
    else if (event.data.type === "offline") show(null);
  });
  tell({ type: "ready" });
})();
