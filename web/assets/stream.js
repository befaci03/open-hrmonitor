/**
 * Keep a WebSocket open, reconnecting with growing pauses until `close()` is called or the
 * server says that we are not welcome.
 */
export function openStream(path, { hello, onMessage, onUp, onDown, onRefused }) {
  let socket;
  let timer;
  let attempts = 0;
  let closed = false;

  function connect() {
    const scheme = location.protocol === "https:" ? "wss:" : "ws:";
    socket = new WebSocket(`${scheme}//${location.host}${path}`);
    socket.onopen = () => {
      if (hello) socket.send(JSON.stringify(hello));
    };
    socket.onmessage = (event) => {
      const message = JSON.parse(event.data);
      if (message.type === "error" && message.code === "unauthorized") {
        close();
        onRefused?.(message.message);
        return;
      }
      if (attempts !== -1) {
        attempts = -1;
        onUp?.();
      }
      onMessage(message);
    };
    socket.onclose = () => {
      if (closed) return;
      onDown?.();
      attempts = Math.max(attempts, 0) + 1;
      // Spread retries out, so a restarted server is not greeted by everyone at once.
      const pause = Math.min(15_000, 500 * 2 ** Math.min(attempts, 5)) * (0.7 + Math.random() * 0.6);
      timer = setTimeout(connect, pause);
    };
  }

  function close() {
    closed = true;
    clearTimeout(timer);
    socket?.close();
  }

  connect();
  return { close };
}
