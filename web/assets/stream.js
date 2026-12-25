/** The server says something at least every 15 seconds. */
const SILENCE_MS = 40_000;
const LONGEST_PAUSE_MS = 8_000;

/**
 * Keep a WebSocket open, reconnecting with growing pauses until `close()` is called or the
 * server says that we are not welcome. `onUp` gets told whether this is a comeback.
 */
export function openStream(path, { hello, onMessage, onUp, onDown, onRefused }) {
  let socket;
  let timer;
  let attempts = 0;
  let up = false;
  let cameUpBefore = false;
  let closed = false;
  let heardAt = 0;
  let speaksUp = false;
  const controller = new AbortController();

  function connect() {
    clearTimeout(timer);
    timer = undefined;
    const current = new WebSocket(`${location.protocol === "https:" ? "wss:" : "ws:"}//${location.host}${path}`);
    socket = current;
    heardAt = Date.now();
    current.onopen = () => {
      if (hello) current.send(JSON.stringify(hello));
    };
    current.onmessage = (event) => {
      if (current !== socket) return;
      heardAt = Date.now();
      const message = JSON.parse(event.data);
      if (message.type === "error" && message.code === "unauthorized") {
        close();
        onRefused?.(message.message);
        return;
      }
      if (!up) {
        up = true;
        attempts = 0;
        onUp?.(cameUpBefore);
        cameUpBefore = true;
      }
      if (message.type === "alive") speaksUp = true;
      else onMessage(message);
    };
    current.onclose = () => current === socket && lost();
  }

  function lost() {
    // On a dead network, a browser can take minutes to close a socket. Do not wait for it.
    const old = socket;
    socket = undefined;
    old?.close();
    if (closed) return;
    up = false;
    onDown?.();
    attempts++;
    // Spread retries out, so a restarted server is not greeted by everyone at once.
    const pause = Math.min(LONGEST_PAUSE_MS, 250 * 2 ** Math.min(attempts, 6)) * (0.7 + Math.random() * 0.6);
    timer = setTimeout(connect, pause);
  }

  const watchdog = setInterval(() => {
    const patience = up ? (speaksUp ? SILENCE_MS : Infinity) : 10_000;
    if (socket && Date.now() - heardAt > patience) lost();
  }, 2_000);

  // The network is back or somebody is looking again: no reason to sit out the rest of the pause.
  const hurry = () => {
    if (closed || document.hidden) return;
    if (timer) connect();
    else if (up && speaksUp && Date.now() - heardAt > SILENCE_MS / 2) lost();
  };
  addEventListener("online", hurry, { signal: controller.signal });
  document.addEventListener("visibilitychange", hurry, { signal: controller.signal });

  function close() {
    closed = true;
    controller.abort();
    clearInterval(watchdog);
    clearTimeout(timer);
    socket?.close();
  }

  connect();
  return { close };
}
