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

  /** The server says something at least every 15 seconds. */
  var SILENCE_MS = 40000;
  /** Three hours at one reading per second. */
  var MAX_MISSED = 10800;
  var MAX_BATCH = 1000;

  /** Stay connected until `close` is called. `onState` gets connecting, online, offline or unpaired. */
  function connect(url, token, onState) {
    var socket = null;
    var timer;
    var closed = false;
    var online = false;
    var failures = 0;
    var heardAt = 0;
    var speaksUp = false;
    // Readings that could not be sent live. They fill the gap in the history later.
    var missed = [];
    var catchingUp = 0;

    function open() {
      var current = new WebSocket(url);
      socket = current;
      heardAt = Date.now();
      onState("connecting");
      current.onopen = function () { current.send(JSON.stringify({ type: "auth", token: token })); };
      current.onmessage = function (event) {
        if (current !== socket) return;
        heardAt = Date.now();
        var message = JSON.parse(event.data);
        if (message.type === "ready") {
          online = true;
          failures = 0;
          catchingUp = 0;
          catchUp();
          onState("online");
          if (onReady) onReady();
        } else if (message.type === "alive") {
          speaksUp = true;
        } else if (message.type === "ack") {
          missed.splice(0, catchingUp);
          catchingUp = 0;
          catchUp();
        } else if (message.type === "error" && message.code === "unauthorized") {
          stop();
          onState("unpaired");
        }
      };
      current.onclose = function () { if (current === socket) lost(); };
    }
    function lost() {
      // A watch that lost its network can take minutes to close a socket. Do not wait for it.
      var old = socket;
      socket = null;
      online = false;
      if (old) old.close();
      if (closed) return;
      onState("offline");
      failures += 1;
      clearTimeout(timer);
      timer = setTimeout(open, failures <= 1 ? 500 : failures <= 3 ? 2000 : failures <= 30 ? 5000 : 20000);
    }
    var watchdog = setInterval(function () {
      var patience = online ? (speaksUp ? SILENCE_MS : Infinity) : 12000;
      if (socket && Date.now() - heardAt > patience) lost();
    }, 3000);
    function send(message) {
      if (!online || !socket || socket.readyState !== 1) return false;
      socket.send(JSON.stringify(message));
      return true;
    }
    function catchUp() {
      var batch = missed.slice(0, MAX_BATCH);
      if (batch.length && send({ type: "history", samples: batch })) catchingUp = batch.length;
    }
    function stop() {
      closed = true;
      clearTimeout(timer);
      clearInterval(watchdog);
      if (socket) socket.close();
    }
    var onReady = null;
    open();
    return {
      /** Kept for the history while offline: a late "live" reading would be a lie. */
      sendHeartRate: function (bpm) {
        if (send({ type: "hr", bpm: bpm })) return;
        missed.push({ ts: Date.now(), bpm: bpm });
        if (missed.length > MAX_MISSED && !catchingUp) missed.shift();
      },
      sendIdle: function () { send({ type: "idle" }); },
      sendBattery: function (percent, charging) { send({ type: "status", battery: percent, charging: charging }); },
      onReady: function (action) { onReady = action; },
      close: stop
    };
  }

  window.hrmConnection = { socketUrl: socketUrl, pair: pair, connect: connect };
})();
