/*
 * Talks to the server. See docs/PROTOCOL.md.
 * Old Galaxy watches come with a browser engine from 2013, so everything in here is ES5 on purpose.
 */
(function () {
  "use strict";

  /** Turn whatever was typed into a WebSocket address, or null. */
  function socketUrl(text) {
    var match = /^(?:(https?|wss?):\/\/)?([a-z0-9.\-]+|\[[0-9a-f:.]+\])(?::(\d{1,5}))?\/*$/i.exec(text.trim());
    if (!match) return null;
    // Without a scheme, only trust the own network with plain text. The token and the heart rate
    // should not cross the internet unencrypted because of a missing "https".
    var secure = match[1] ? /^(https|wss)$/i.test(match[1]) : !isNearby(match[2]);
    return (secure ? "wss://" : "ws://") + match[2] + ":" + (match[3] || (secure ? 443 : 7373)) + "/ws/device";
  }

  /** Whether this name or address looks like it belongs to a home network or VPN. */
  function isNearby(host) {
    if (host.indexOf(".") < 0 || host.charAt(0) === "[") return true;
    if (/^\d+\.\d+\.\d+\.\d+$/.test(host)) {
      return /^(10|127|192\.168|169\.254|172\.(1[6-9]|2\d|3[01])|100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7]))\./.test(host);
    }
    return /(^|\.)(local|lan|home|internal|intranet|private|corp|localdomain|home\.arpa|box|ts\.net)$/i.test(host);
  }

  /** Trade the code from the dashboard for a permanent token. `done(problem, token)` runs once. */
  function pair(url, code, name, model, done) {
    var socket;
    var timer;
    function finish(problem, token) {
      if (!done) return;
      clearTimeout(timer);
      var callback = done;
      done = null;
      socket.close();
      callback(problem, token);
    }
    socket = new WebSocket(url);
    timer = setTimeout(function () { finish("unreachable"); }, 12000);
    socket.onopen = function () {
      socket.send(JSON.stringify({ type: "pair", code: code, name: name, kind: "tizen", model: model }));
    };
    socket.onmessage = function (event) {
      var message = JSON.parse(event.data);
      if (message.type === "paired") finish(null, message.token);
      else finish("code");
    };
    socket.onclose = function () { finish("unreachable"); };
  }

  /** Stay connected until `close` is called. `onState` gets connecting, online, offline or unpaired. */
  function connect(url, token, onState) {
    var socket;
    var timer;
    var watchdog;
    var closed = false;
    var online = false;
    var pause = 1000;

    function open() {
      var current = new WebSocket(url);
      socket = current;
      onState("connecting");
      // A watch that lost its network can take minutes to notice by itself.
      watchdog = setTimeout(function () { if (!online) current.close(); }, 12000);
      current.onopen = function () { current.send(JSON.stringify({ type: "auth", token: token })); };
      current.onmessage = function (event) {
        var message = JSON.parse(event.data);
        if (message.type === "ready") {
          online = true;
          pause = 1000;
          onState("online");
        } else if (message.type === "error" && message.code === "unauthorized") {
          closed = true;
          onState("unpaired");
        }
      };
      current.onclose = function () {
        clearTimeout(watchdog);
        online = false;
        if (closed) return;
        onState("offline");
        timer = setTimeout(open, pause);
        pause = Math.min(pause * 2, 15000);
      };
    }
    function send(message) {
      if (online && socket.readyState === 1) socket.send(JSON.stringify(message));
    }
    open();
    return {
      /** Dropped while offline: a late "live" reading would be a lie. */
      sendHeartRate: function (bpm) { send({ type: "hr", bpm: bpm }); },
      sendIdle: function () { send({ type: "idle" }); },
      close: function () {
        closed = true;
        clearTimeout(timer);
        clearTimeout(watchdog);
        socket.close();
      }
    };
  }

  window.hrmConnection = { socketUrl: socketUrl, pair: pair, connect: connect };
})();
