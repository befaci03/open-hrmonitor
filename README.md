# open-hrmonitor

Your heart rate, live, on your stream, your Stream Deck and your own dashboard. No subscription, no
cloud: everything runs on your computer.

Made with Claude since Pulsoid is paid and that I want it as soon as possible... ugh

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

## Get started

1. **Build** (see [below](#build)), then start the server:

   ```sh
   build/dist/hrmonitor
   ```

2. **Create your account** with the setup link that the server prints on its first start.
3. **Install the app on your watch: [step-by-step guide](android/wear/README.md).**
4. On the dashboard, open **Devices**, choose **Pair a device** and type the code on the watch.
5. Open **Widgets**, create one and paste its link into a Browser source in OBS or Streamlabs.

No watch at hand? Let a simulated one do the sweating:

```sh
build/dist/hrm-simulator --code 123456    # the code from "Pair a device"
```

## Widgets

Each widget is made in one of three modes. You can switch at any time.

- **Default**: pick a style, colors, a font size, a heart and its animations.
- **Custom**: a visual editor. Drag, resize and rotate texts, hearts, shapes, pictures, gauges and
  charts, and drag the edges of the canvas to change the size of the widget.
- **Custom with code**: your own HTML, CSS and JavaScript, in a sandbox. See
  [Widgets with code](docs/WIDGETS.md#widgets-with-code).

![The visual editor](docs/images/editor.png)

Hearts can be your own picture (PNG, JPEG, JPEG XL, WebP, AVIF, SVG or GIF) and can be animated by
your heart rate, by stages you define, at a fixed speed, or by other apps such as Streamer.bot. All
of that is explained in [docs/WIDGETS.md](docs/WIDGETS.md).

A widget link lets anyone who has it read your current heart rate, so keep it off your stream. If it
leaks, **Create new links** makes the old ones useless.

## OpenDeck plugin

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

## Server options

| Option | Environment | |
| --- | --- | --- |
| `--bind` | `HRM_BIND` | Address, IP or port to listen on, `0.0.0.0:7373` by default |
| `--data-dir` | `HRM_DATA_DIR` | Where the database lives |
| `--behind-proxy` | `HRM_BEHIND_PROXY` | Trust an HTTPS reverse proxy that runs in a container or on another computer |
| `--allow-public-http` | `HRM_ALLOW_PUBLIC_HTTP` | Answer the internet without HTTPS. Better not. |
| `--no-mdns` | `HRM_NO_MDNS` | Do not announce the server on the network |

Lost your password? Run `hrmonitor reset-account`, then start the server again for a new setup link.
Devices, widgets and history are kept.

`hrmonitor backup copy.db` saves everything into one file, also while the server runs. Keep it private:
it holds your readings and widget links.

If the watch does not find the server, allow TCP port 7373 (and UDP 5353 for automatic discovery) in
the firewall of your computer.

### Using it away from home

On your own network, traffic is plain HTTP. That is fine at home, but not on the internet, so the server
**refuses visitors from the internet** that reach it directly, for example through a forwarded port.
Use one of these instead:

- **A VPN** such as WireGuard or Tailscale. Nothing to set up here, just use the address of your computer
  inside the VPN.
- **A reverse proxy or tunnel with HTTPS** on the same computer. With Caddy:

  ```
  hr.example.com {
      reverse_proxy 127.0.0.1:7373
  }
  ```

  Start the server with `--bind 127.0.0.1:7373`, so that the proxy is the only way in. Then type
  `hr.example.com` as the server address on your devices.

If the proxy runs in a container or on another computer, add `--behind-proxy`. Proxies other than Caddy
may need to be told to pass on the `Host` header and to set `X-Forwarded-For` and `X-Forwarded-Proto`.
If something about this looks wrong, the dashboard tells you.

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

Found a hole? Please report it privately through the **Security** tab of the repository.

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

Want to connect something else? [docs/PROTOCOL.md](docs/PROTOCOL.md) describes all messages.

## Not a medical device

Readings come from consumer sensors and are meant for fun. Do not base health decisions on them.

## License

[MIT](LICENSE). The bundled Archivo typeface is under the
[SIL Open Font License](web/assets/archivo-OFL.txt).
