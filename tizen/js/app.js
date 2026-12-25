(function () {
  "use strict";

  var HEALTH = "http://tizen.org/privilege/healthinfo";
  var INTERVALS = [1, 2, 5, 10, 30];
  /** The sensor reports a negative value while the watch is not worn. */
  var OFF_WRIST = -3;

  var connection = null;
  var connectionState = "offline";
  var bpm = null;
  var onWrist = true;
  var lastSent = 0;
  var problem = "";
  var batteryListener = null;

  function id(name) { return document.getElementById(name); }

  // Storage

  function read(key, fallback) {
    var value = localStorage.getItem(key);
    return value === null ? fallback : JSON.parse(value);
  }
  function write(key, value) { localStorage.setItem(key, JSON.stringify(value)); }

  // Screens

  function open(name) {
    ["main", "pairing", "settings"].forEach(function (screen) { id(screen).hidden = screen !== name; });
    if (name === "pairing") {
      id("server").value = read("server", "");
      id("code").value = "";
    }
    show();
  }

  function status() {
    if (connection) {
      if (connectionState === "offline") return "Server not reachable";
      if (connectionState === "connecting") return "Connecting";
      if (!onWrist) return "Not on your wrist";
      return bpm === null ? "Looking for a pulse" : "Live";
    }
    if (problem) return problem;
    return read("token", null) ? "Ready" : "Not paired yet";
  }

  function showSwitch(name, key, label) {
    var on = read(key, false);
    id(name).setAttribute("aria-checked", String(on));
    id(name).textContent = label + (on ? ": on" : ": off");
  }

  function show() {
    var paired = read("token", null) !== null;
    id("status").textContent = status();
    id("bpm").textContent = bpm === null ? "--" : bpm;
    id("toggle").textContent = connection ? "Stop" : paired ? "Start" : "Pair";
    id("interval").textContent = "Send every " + read("interval", 1) + " s";
    showSwitch("auto-start", "autoStart", "Start when opened");
    showSwitch("screen-on", "screenOn", "Keep screen on");
    id("paired-with").textContent = paired ? "Paired with " + read("server", "") : "Not paired yet";
    id("pair-again").textContent = paired ? "Pair again" : "Pair";
  }

  // Measuring

  function onReading(info) {
    if (info.heartRate === OFF_WRIST) {
      if (onWrist && connection) connection.sendIdle();
      onWrist = false;
      bpm = null;
    } else if (info.heartRate > 0) {
      onWrist = true;
      bpm = info.heartRate;
      // Readings do not arrive on the dot, so a little early still counts.
      if (Date.now() - lastSent >= read("interval", 1) * 1000 - 300) {
        lastSent = Date.now();
        connection.sendHeartRate(bpm);
      }
    }
    show();
  }

  /** Tell the server now, after every reconnection and whenever it changes. */
  function watchBattery() {
    function tell(battery) {
      if (connection) connection.sendBattery(Math.round(battery.level * 100), battery.isCharging);
    }
    function ask() {
      try {
        tizen.systeminfo.getPropertyValue("BATTERY", tell, function () {});
      } catch (error) {
        console.warn("cannot read the battery: " + error.message);
      }
    }
    connection.onReady(ask);
    try {
      if (batteryListener === null) batteryListener = tizen.systeminfo.addPropertyValueChangeListener("BATTERY", tell);
    } catch (error) {
      console.warn("cannot watch the battery: " + error.message);
    }
  }

  function keepAwake(on) {
    // The processor has to stay awake even when the screen does not.
    try {
      if (!on) {
        tizen.power.release("CPU");
        tizen.power.release("SCREEN");
      } else {
        tizen.power.request("CPU", "CPU_AWAKE");
        if (read("screenOn", false)) tizen.power.request("SCREEN", "SCREEN_NORMAL");
      }
    } catch (error) {
      console.warn("cannot control power: " + error.message);
    }
  }

  function start() {
    problem = "";
    withPermission(function () {
      if (connection) return;
      connection = hrmConnection.connect(hrmConnection.socketUrl(read("server", "")), read("token", ""), function (state) {
        connectionState = state;
        if (state === "unpaired") {
          stop();
          localStorage.removeItem("token");
          problem = "Removed from the server";
        }
        show();
      });
      watchBattery();
      try {
        tizen.humanactivitymonitor.start("HRM", onReading);
        keepAwake(true);
      } catch (error) {
        stop();
        problem = "This watch has no heart rate sensor";
      }
      show();
    });
  }

  function stop() {
    if (!connection) return;
    try {
      tizen.humanactivitymonitor.stop("HRM");
    } catch (error) {
      console.warn("sensor was not running: " + error.message);
    }
    keepAwake(false);
    connection.sendIdle();
    connection.close();
    connection = null;
    bpm = null;
    onWrist = true;
    show();
  }

  /** Tizen 4 and newer ask the wearer. Older versions settled it during installation. */
  function withPermission(action) {
    if (!tizen.ppm) {
      action();
      return;
    }
    function refused() {
      problem = "Allow access to sensors in the watch settings";
      show();
    }
    if (tizen.ppm.checkPermission(HEALTH) === "PPM_ALLOW") action();
    else {
      tizen.ppm.requestPermission(HEALTH, function (answer) {
        if (answer === "PPM_ALLOW_FOREVER") action();
        else refused();
      }, refused);
    }
  }

  // Pairing

  function submitPairing() {
    var code = id("code").value.trim();
    var server = id("server").value.trim();
    var url = hrmConnection.socketUrl(server);
    var message = id("message");
    if (!/^\d{6}$/.test(code)) {
      message.textContent = "Enter all 6 digits.";
      return;
    }
    if (!url) {
      message.textContent = "Check the server address.";
      return;
    }
    id("pair").disabled = true;
    message.textContent = "Pairing";
    model(function (name) {
      hrmConnection.pair(url, code, name, name, function (failure, token) {
        id("pair").disabled = false;
        if (failure) {
          message.textContent = failure === "code"
            ? "Wrong or expired code. Get a new one from the dashboard."
            : "No answer from that address. Is the watch on the same network?";
          return;
        }
        stop();
        write("server", server);
        write("token", token);
        problem = "";
        open("main");
      });
    });
  }

  function model(done) {
    try {
      tizen.systeminfo.getPropertyValue("BUILD", function (build) {
        done("Samsung " + build.model);
      }, function () { done("Galaxy watch"); });
    } catch (error) {
      done("Galaxy watch");
    }
  }

  // Wiring

  id("toggle").addEventListener("click", function () {
    if (connection) stop();
    else if (read("token", null)) start();
    else open("pairing");
  });
  id("open-settings").addEventListener("click", function () { open("settings"); });
  id("pair").addEventListener("click", submitPairing);
  id("pair-again").addEventListener("click", function () { open("pairing"); });
  id("interval").addEventListener("click", function () {
    write("interval", INTERVALS[(INTERVALS.indexOf(read("interval", 1)) + 1) % INTERVALS.length]);
    show();
  });
  id("auto-start").addEventListener("click", function () {
    write("autoStart", !read("autoStart", false));
    show();
  });
  id("screen-on").addEventListener("click", function () {
    write("screenOn", !read("screenOn", false));
    if (connection) {
      keepAwake(false);
      keepAwake(true);
    }
    show();
  });
  document.addEventListener("tizenhwkey", function (event) {
    if (event.keyName !== "back") return;
    if (id("main").hidden) open("main");
    // While sharing, step into the background instead of ending it.
    else if (connection) tizen.application.getCurrentApplication().hide();
    else tizen.application.getCurrentApplication().exit();
  });
  // The bezel or crown scrolls whatever screen is open.
  document.addEventListener("rotarydetent", function (event) {
    var screen = document.querySelector(".screen:not([hidden])");
    screen.scrollTop += event.detail.direction === "CW" ? 60 : -60;
  });

  open("main");
  if (read("autoStart", false) && read("token", null)) start();
})();
