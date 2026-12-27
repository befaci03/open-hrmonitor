<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/banner-dark.png">
  <img alt="Open HR Monitor: your heart rate, live, on your stream" src="docs/images/banner-light.png">
</picture>

# Open HR Monitor

> [!NOTE]
> This is still in development but can still be used, has already been tested and it just works fine, every feature does (as of the [latest commit](https://github.com/befaci03/open-hrmonitor/commits/develop))

[![CI](https://github.com/befaci03/open-hrmonitor/actions/workflows/ci.yml/badge.svg)](https://github.com/befaci03/open-hrmonitor/actions/workflows/ci.yml)

Your heart rate, live, on your stream, your Stream Deck and your own dashboard. No subscription, no cloud: everything runs on your computer.

Made with Claude since Pulsoid is paid and that I want it as soon as possible... ugh

[Get started](#get-started) or read the [guides](#guides).

![The dashboard, with a chart of the heart rate on ECG paper](docs/images/dashboard.png)

```
Galaxy Watch ─┐                        ┌─ Dashboard in the browser
Phone app ────┼─ WebSocket ─ hrmonitor ┼─ Widgets for OBS and Streamlabs
Tizen watch ──┘              (Rust)    └─ OpenDeck / Stream Deck keys
```

## What you can connect

| Device | App | Delay |
| --- | --- | --- |
| Galaxy Watch 4, 5, 6, 7, 8, FE, Ultra and other Wear OS watches | [Watch app](android/wear/README.md) | Live |
| Galaxy Watch (2018), Active, Active2, Watch3, Gear S2 and newer Gears | [Tizen app](tizen/README.md) | Live |
| Galaxy Fit, Fit2, Fit3 | [Phone app](android/mobile/README.md), through Samsung Health | **Minutes or more** |
| Chest straps and other Bluetooth heart rate sensors | [Phone app](android/mobile/README.md) | Live |

A Galaxy Fit cannot run apps and does not hand out live readings, so its heart rate only shows up
after Samsung Health synced it. That is enough for a history, but not for a live overlay.

## Guides

| | |
| --- | --- |
| **Install on** | [Galaxy Watch and Wear OS](android/wear/README.md), [Android phone](android/mobile/README.md), [older Galaxy watches](tizen/README.md), [OpenDeck](plugins/opendeck/README.md) |
| **Design** | [Widgets, with recipes to copy](docs/WIDGETS.md) |
| **Automate** | [When your heart races, switch the scene, the lights or anything else](docs/AUTOMATIONS.md) |
| **Connect** | [Streamer.bot, Home Assistant and scripts](docs/INTEGRATIONS.md), or [your own app](docs/SDK.md) |
| **Run** | [Server, autostart, backups, remote access](docs/SERVER.md) and [the dashboard](docs/DASHBOARD.md) |
| **Fix** | [If something does not work](docs/TROUBLESHOOTING.md) |
| **Build on it** | [Working on the code](docs/DEVELOPMENT.md), [protocol](docs/PROTOCOL.md), [ideas](docs/IDEAS.md) |

## Get started

1. **[Download](https://github.com/befaci03/open-hrmonitor/releases)** it for your system, unpack it and start
   `hrmonitor` ([more about that](docs/SERVER.md#get-it)). Or [build it](#build), and then start the server:

```sh
build/dist/hrmonitor
```

2. **Create your account** with the setup link that the server prints on its first start.
3. **Install the app on your watch: [step-by-step guide](android/wear/README.md).**
4. On the dashboard, open **Devices**, choose **Pair a device** and type the code on the watch.
5. Open **Widgets**, create one and paste its link into a Browser source in OBS or Streamlabs.

**Rather be guided?** Open this repository in Claude Code, Codex, Gemini CLI, GitHub Copilot, OpenCode or another coding agent and say "help me set this up". It brings a [skill](.agents/skills/setup-hrmonitor/SKILL.md) that asks what you have, runs the commands and walks you through the rest.

No watch at hand? Let a simulated one do the sweating:

```sh
build/dist/hrm-simulator --code 123456    # the code from "Pair a device"
```

## Widgets

![The six styles](docs/images/styles.png)

Each widget is made in one of three modes. You can switch at any time.

- **Default**: pick a style, size and colors, a heart and its animations.
- **Custom**: a visual editor. Drag, resize and rotate texts, hearts, shapes, pictures, gauges and
  charts, and drag the edges of the canvas to change the size of the widget.
- **Custom with code**: your own HTML, CSS and JavaScript, in a sandbox. See
  [Custom with code](docs/WIDGETS.md#custom-with-code).

![The visual editor](docs/images/editor.png)

Hearts can be your own picture (PNG, JPEG, JPEG XL, WebP, AVIF, SVG or GIF) and can be animated by
your heart rate, by stages you define, at a fixed speed, or by [other apps](docs/INTEGRATIONS.md) such
as Streamer.bot. [docs/WIDGETS.md](docs/WIDGETS.md) explains all of it and has recipes to copy.

A widget link lets anyone who has it read your current heart rate, so keep it off your stream. If it
leaks, **Create new links** makes the old ones useless.

## Automations

![Automations on the dashboard, each with a small chart of when it runs](docs/images/automations.png)

When your heart races, switch the OBS scene, play an animation, dim the lights or let your bot tease you.
React to limits, ranges, effort zones, sudden jumps, new highs and more. See [docs/AUTOMATIONS.md](docs/AUTOMATIONS.md).

## OpenDeck plugin

![Keys drawn by the plugin](docs/images/keys.png)

Two actions: **Heart rate**, with its own looks and lots of options, and **Web widget**, which
mirrors a widget from the dashboard. See [plugins/opendeck](plugins/opendeck/README.md).

## Build

You need [CMake](https://cmake.org) 3.24 or newer, Ninja, a [Rust](https://rustup.rs) toolchain and a
C compiler (for SQLite). The Android apps also need a JDK 17 or newer and the Android SDK, which is
found through `ANDROID_HOME`. Without the SDK they are left out.

```sh
cmake --preset default          # everything this machine can build
cmake --build --preset default
ctest --preset default
```

| In `build/dist` | |
| --- | --- |
| `hrmonitor` | Server with the dashboard built in. A single file, copy it anywhere. |
| `hrm-simulator` | Simulated watch |
| `open-hrmonitor.streamDeckPlugin` | OpenDeck plugin |
| `open-hrmonitor-watch.apk` | Wear OS app |
| `open-hrmonitor-phone.apk` | Phone app |
| `tizen/` | Tizen project, or a signed `.wgt` if you set `HRM_TIZEN_PROFILE` |

`--preset desktop` skips the apps and builds into `build-desktop`. `--preset debug` does the same into
`build-debug`, with a server that reads `web/` from disk, so you can edit the dashboard and just
reload. Single parts can be switched off with `-DHRM_BUILD_SERVER=OFF`, and likewise `SIMULATOR`,
`OPENDECK`, `ANDROID` and `TIZEN`.

> The apps are signed with your local debug key unless `HRM_KEYSTORE`, `HRM_KEYSTORE_PASSWORD`,
> `HRM_KEY_ALIAS` and `HRM_KEY_PASSWORD` are set. Updates only install over an app signed with the
> same key.

## Run it every day

Lost your password? `hrmonitor reset-account`. Want a copy of everything? `hrmonitor backup copy.db`, and `hrmonitor restore copy.db` brings it back.

[docs/SERVER.md](docs/SERVER.md) explains all options, how to start the server by itself, how to update,
and how to **use it away from home**. Do not just forward a port: the server refuses visitors from the
internet without HTTPS, and tells you what to do instead.

## Security

- One account, with a password hashed with Argon2id. Creating it needs the link from the terminal.
- Sign-in attempts are limited, per address and in total.
- Watches get a token of their own that you can revoke on the **Devices** page. Pairing codes work once
  and expire after five minutes or five wrong guesses.
- Widget links only read the current heart rate. Trigger links only play animations.
- Widgets with code run in a sandbox, away from your account. They do see your heart rate and can send
  it elsewhere, so mind whose code you use.
- The database is only readable by you. It is not encrypted, and neither are backups.
- On a network you share with strangers, such as in a café, others can reach the sign-in page and might
  read along. Use `--bind 127.0.0.1:7373` there, or a VPN.

Found a hole? Please [report it privately](SECURITY.md).

## What is where

| | |
| --- | --- |
| `crates/server` | Server: HTTP API, WebSockets, SQLite |
| `crates/protocol` | Messages and widget format, shared by everything in Rust |
| `crates/simulator` | Simulated watch |
| `web` | Dashboard and widgets, in plain HTML, CSS and JavaScript |
| `android/wear`, `android/mobile` | Kotlin apps for watches and phones |
| `tizen` | App for older Galaxy watches |
| `plugins/opendeck` | OpenDeck plugin |
| `.agents/skills` | Setup guide for coding agents. `.claude/skills` points Claude Code to it. |
| `sdk` | Libraries for your own apps: npm, Go, C#, Python, Rust and C |
| `assets/brand` | Logo and banner, and the script that makes all icons from them |

[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) explains how it fits together and where to add things.
[CONTRIBUTING.md](CONTRIBUTING.md) is the short version for your first pull request.

## Not a medical device

Readings come from consumer sensors and are meant for fun. Do not base health decisions on them.

## License

This project uses the [MIT](LICENSE): see the [license](LICENSE)

The bundled Archivo typeface is under the [SIL Open Font License](web/assets/archivo-OFL.txt)
