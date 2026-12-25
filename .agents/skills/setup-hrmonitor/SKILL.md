---
name: setup-hrmonitor
description: Walks a person through setting up Open HR Monitor from this repository, from getting the server to a heart rate on their stream. Connects a Galaxy Watch or other Wear OS watch, an older Tizen watch, a Galaxy Fit, a Bluetooth chest strap or a simulated watch, then OBS, Streamlabs, OpenDeck or a Stream Deck. Use when someone wants to install, set up, connect, pair, update or repair any of these, or asks why no heart rate shows up.
license: MIT
compatibility: Needs a shell on the person's own computer, on the same network as the watch or phone.
---

# Set up Open HR Monitor

You run the commands, the person does what only a human can: tap on the watch, wear the strap, choose a
password. The goal is **their heart rate where they want to see it**, not a finished build.

The guides in this repository are the source of truth. Read the one you need before each part, and follow
it instead of your memory. This skill tells you the order, what to check and who does what. If a guide
turns out to be wrong, say so and offer to fix it.

## How to guide

- Speak the person's language, in plain words. They may never have opened a terminal.
- **One step at a time.** Give a step, say what they should see, and wait for their answer. Never send
  the whole guide at once.
- Do yourself what you can do yourself. Do not hand over commands that you could run.
- Check every step before the next one. "It should work now" is not a check.
- When something fails, read the message, name the likely cause and try one thing. Do not start over.

## Rules

- **Ask before** you install programs, use `sudo`, change the firewall, add something to autostart or
  replace an existing database. Say what it does in one sentence.
- **Never ask for the dashboard password**, and do not create the account for them. They do that in
  their browser.
- **Links are secrets**: everything after `setup=`, `/w/` and `/hook/`. Pass the setup link on to the
  person, but never put any of them into files, commits, issues or searches. You do not need the widget
  link, they paste it themselves.
- **Do not open the server to the internet.** No port forwarding and no `--allow-public-http`. For use
  away from home, follow "Using it away from home" in `docs/SERVER.md`.
- Do not delete their data. `hrmonitor.db` holds their whole history. Before an update or a restore, make
  a backup with `hrmonitor backup <file>`.
- This is for fun and not a medical device. Do not interpret their readings.

## 1. Look around

Find out yourself, without asking:

- **Where you run.** You need the person's own computer. In a cloud sandbox, a container or WSL, watches
  cannot reach a server that you start. Say so, and let them run the commands on their computer.
- **System and tools**: `cmake`, `ninja`, `cargo`, a C compiler, and for the apps `java` (17 or newer),
  the Android SDK and `adb`. Look in the usual folders too, such as `~/Android/Sdk/platform-tools`.
- **What is there already**: `build/dist`, and a running server:

  ```sh
  curl -s http://localhost:7373/healthz        # says "ok"
  curl -s http://localhost:7373/api/status     # version, and whether an account is missing
  ```

  If it runs, keep it and skip to the first part that is missing.

Then ask, in one go:

1. Which watch, band or strap do you have? The exact model matters.
2. Where do you want to see it? OBS, Streamlabs, Stream Deck, or only in the browser?
3. Does OBS run on this computer or on another one?

## 2. Pick the way in

| They have | Way | Delay |
| --- | --- | --- |
| Galaxy Watch 4 or newer, FE, Ultra, or another Wear OS watch | [Wear OS](references/devices.md#wear-os) | Live |
| Galaxy Watch (2018), Active, Active2, Watch3, or a Gear with a heart rate sensor | [Tizen](references/devices.md#tizen) | Live |
| Galaxy Fit, Fit2, Fit3 | [Phone, Samsung Health](references/devices.md#galaxy-fit) | **Minutes or more** |
| Chest strap, or a watch that can broadcast its heart rate | [Phone, Bluetooth](references/devices.md#bluetooth-sensor) | Live |
| Nothing yet, or they only want to look around | [Simulator](references/devices.md#simulator) | Live |
| Apple Watch, or something else | [Anything else](references/devices.md#anything-else) | Depends |

Not sure between Wear OS and Tizen? A Galaxy Watch with a number of 4 or higher has Wear OS.

**Say it before you start** when the answer will disappoint: a Galaxy Fit never gets live, so it is no
good for a stream overlay. Do not let them find out after an hour.

## 3. Get the programs

Look at the [releases](https://github.com/befaci03/open-hrmonitor/releases) first. If there is one with what they
need, use it: no compiler, no waiting. "Get it" in `docs/SERVER.md` says which file is for what. Put the
unpacked folder somewhere it can stay, not into the downloads.

Otherwise build it.

Follow "Build" in `README.md`. Only build what they need: `--preset desktop` for the server, simulator and
plugin, `--preset default` if they also need an Android or Tizen app.

- The desktop preset puts everything in `build-desktop/dist` instead of `build/dist`.
- CMake remembers what was missing. After installing the Android SDK or Java later, configure again with
  `cmake --preset default -DHRM_BUILD_ANDROID=ON`.
- Let the person accept the licenses of the Android SDK. That is not yours to accept.
- The first build takes a few minutes. Say so.

**Check**: the files are in the `dist` folder and `hrmonitor --version` answers.

## 4. Start the server

Start it so that it **survives the end of your session**. A process in the background of your harness often
dies with it. Either the person runs it in a terminal of their own, or you offer the autostart from
`docs/SERVER.md`.

Then pass on the line `Create your account: …` from its output, and let them open it in a browser **on this
computer**. The link changes with every start until there is an account.

**Check**: `/api/status` says `"setup_required":false`.

## 5. Try it without a watch

Do this even if they have a watch. It takes a minute and proves that server, network and widget work, so
that any later problem is on the way from the watch.

Follow [Simulator](references/devices.md#simulator). **Check**: they see a moving heart rate under **Live**.
Stop the simulator afterwards.

## 6. Connect their device

Read the section from step 2 in [references/devices.md](references/devices.md) and the guide it names.

**Check**: the server says `paired device …`, the person sees their own heart rate under **Live**, and it
changes. Ask them for the number.

## 7. Put it on screen

Read the section you need in [references/outputs.md](references/outputs.md): OBS and Streamlabs, OpenDeck,
and automations.

**Check**: ask what they see there. A widget hides while nobody is measuring, so the device has to send
while you look.

## 8. Finish

- Turn off what was only needed for the installation, such as debugging on the watch.
- Remove the simulated watch under **Devices**.
- Offer once: start the server automatically, and make a backup now and then. Both are in
  `docs/SERVER.md`.
- Tell them in a few lines how to use it from now on: what to start, what to tap, where to look.
- Say honestly what you did not get to see working.

If the device is not one that others have confirmed yet, a
[device report](https://github.com/befaci03/open-hrmonitor/issues/new?template=device.yml) helps the next
person. Offer to write the text. They send it, after checking that no links are in it.

## When something does not work

Cut the way in half. Does the simulator show up under **Live**?

- **No**: it is the server. See "Server" in `docs/TROUBLESHOOTING.md`.
- **Yes, but not the watch**: it is the network or the device. Open `http://<address>:7373` in the browser
  of a phone in the same Wi-Fi. If that fails too, it is the firewall or a guest network. If it opens, go
  to the end of the guide for that device.
- **Live works, but not the widget**: see "Widgets in OBS" in `docs/TROUBLESHOOTING.md`.

`RUST_LOG=debug` makes the server say more. Still stuck after that? Help them write a bug report with what
you tried, without links and tokens.
