# Working on the code

## How it fits together

```
device ──/ws/device──▶ ws.rs ──▶ hub.rs ──▶ dashboard, widgets, plugin (/ws/live, /ws/widget)
                         │
                         └─────▶ db.rs (SQLite)
```

- **`crates/protocol`** has every message and the widget format. The server and the plugin share it.
- **`hub.rs`** knows who is measuring, picks the active device and tells every viewer.
- **Automations**: `rules.rs` decides when, without any side effects, so it is easy to test.
  `automations.rs` listens to the hub and does things, `obs.rs` talks to OBS.
- **Integrations**: `integrations.rs` holds the conversation with an app and the WebSocket protocols,
  `rtc.rs` does the same over WebRTC, and `discord.rs` talks to the Discord app. `packed.rs` is the format of the
  [SDK protocol](SDK.md), which the libraries in `sdk` speak.
- **A widget is a layout**: a canvas with elements. Default styles are turned into one on the server
  (`Preset::layout`), so the two renderers only ever draw layouts: `widget-view.js`, `drawers.js`,
  `paint.js` and `motion.js` in browsers, and `render.rs`, `paint.rs` and `motion.rs` on keys.
- **The gallery** is `online.rs` with `online.js` and `gallery.js`. [service](../service/README.md) has the official
  gallery and the list of known ones, [gallery-srv](../gallery-srv/README.md) is a server for more of them, with
  a website that borrows its looks and drawing code from `web`. `look.js` there is a twin of `Preset::layout`.
- **The visual editor** is `canvas-editor.js`. `elements.js` lists what can be added and
  `element-panel.js` has its settings, made of the fields in `controls.js`.
- **`web`** is plain JavaScript modules without a build step. Release builds embed it in the server.
- **Texts** of the dashboard are written in English and go through `i18n.js`: ``t("Save")``,
  ``t`Delete ${name}?` ``, or `plural(count, "{0} day", "{0} days")`. Afterwards, `bun tools/locales.ts` collects
  them in `web/assets/locales/en.json`.
- **`android/core`** has the connection code that both Kotlin apps share.

## Run it while you work

```sh
cargo run -p hrm-server -- --data-dir /tmp/hrm      # reads web/ from disk, just reload the page
cargo run -p hrm-simulator -- --code 123456
```

A separate `--data-dir` keeps your own data out of it. `make run` does the same, and `make help` lists the other
shortcuts. They only call CMake, Cargo, Gradle and Bun, so on Windows use the commands on this page.

## Test

```sh
ctest --preset default                               # everything
cargo test --workspace                               # Rust
cargo clippy --workspace --all-targets
cargo fmt --all
cd android && ./gradlew test                         # Kotlin
cd gallery-srv && bun install && bun test            # gallery server
make test-sdk                                        # libraries for other apps
```

The tests in `crates/server/tests` start a real server and talk to it like a watch or a browser would.

## Release a version

1. Change `version` in `Cargo.toml` and run `cargo check`, which updates `Cargo.lock`. Commit both.
2. Tag that commit with the same number and push the tag: `git tag v0.2.0 && git push origin v0.2.0`.
3. GitHub builds everything and leaves a draft under **Releases**. Look at it and publish it.

To only try the build, start **Release** by hand under **Actions**.

The apps are left out unless the repository has a key to sign them, as secrets under **Settings**,
**Secrets and variables**, **Actions**:

| Secret | |
| --- | --- |
| `HRM_KEYSTORE_BASE64` | The keystore, from `base64 -w0 <file>` |
| `HRM_KEYSTORE_PASSWORD`, `HRM_KEY_ALIAS` | As below |
| `HRM_KEY_PASSWORD` | Only if it is another one |

Make a keystore with `keytool -genkeypair -v -keystore hrmonitor.jks -alias hrmonitor -keyalg RSA -keysize 4096
-validity 10000`, and **keep a copy somewhere safe**. Without it, nobody can update the apps they have.

## Publish the libraries

Each library in `sdk` has a version of its own, and none are in a registry yet. Once one is, change the **Install**
section of its README and the note in [SDK.md](SDK.md).

| Library | From its folder | Version in |
| --- | --- | --- |
| npm | `bun publish` | `package.json` |
| Python | `uv build && uv publish` | `pyproject.toml` |
| Rust | `cargo publish` | `Cargo.toml` |
| C# | `dotnet pack OpenHrMonitor -o out && dotnet nuget push out/*.nupkg --source nuget.org` | `OpenHrMonitor.csproj` |
| Go | `git tag sdk/go/v0.1.0`, then push the tag | The tag |
| C | Nothing to publish, people copy the two files | |

## Build options

| `-D…` | |
| --- | --- |
| `HRM_BUILD_SERVER`, `_SIMULATOR`, `_OPENDECK`, `_ANDROID`, `_TIZEN` | `OFF` leaves that part out |
| `HRM_OPENDECK_TARGETS` | Rust targets to pack into the plugin |
| `HRM_TIZEN_PROFILE` | Certificate profile to sign the Tizen app with |

The apps are signed with your local debug key unless these are set in the environment: `HRM_KEYSTORE`,
`HRM_KEYSTORE_PASSWORD`, `HRM_KEY_ALIAS` and `HRM_KEY_PASSWORD`. Updates only install over an app with the
same signature, so keep that key.

## Add something

**A movement** for animations: describe it in `web/assets/effects.json` and add its name to `Effect` in
`crates/protocol/src/animation.rs`. Editor, browser and keys pick it up from there.

**A Default look**: add it to `PresetStyle` and `Preset::layout` in `crates/protocol/src/widget.rs`, and
to `STYLES` in `web/assets/widgets.js`.

**An element**: add it to `ElementKind`, draw it in `drawers.js` and `render.rs`, list it in `KINDS` and
`ADDABLE` in `web/assets/elements.js`, and give it settings in `element-panel.js`.

**A shape**: add its outline to `web/assets/shapes.json`, its name to `Shape` in
`crates/protocol/src/widget.rs` and to `SHAPES` in `element-panel.js`.

**A sound**: add it to `Voice` in `crates/protocol/src/widget.rs` and to `web/assets/sounds.js`.

**A trigger**: add it to `Trigger` in `rules.rs`, to `TRIGGERS`, `describeTrigger` and the fields in
`web/assets/automations.js`, and give it a picture in `drawings.js`.

**An action**: add it to `Action` in `rules.rs`, do it in `perform` in `automations.rs`, and add it to
`ACTIONS`, `describeAction` and `actionFields` in `web/assets/automations.js`.

**A language**: copy `web/assets/locales/en.json` to a file named after the language, such as `fr.json`, and
translate the values, not the keys. `{0}` is where a value goes. Entries with `one` and `other` depend on a number,
and may have the other [plural forms](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Global_Objects/Intl/PluralRules)
of the language too. Then add it to `LANGUAGES` in `web/assets/i18n.js`. Whatever you leave out shows up in English,
and `bun tools/locales.ts` says what is missing. Errors from the server are only in English.

**Something in the SDK protocol**: change `packed.rs` and run `HRM_UPDATE_VECTORS=1 cargo test -p hrm-server packed`,
which writes new examples to `sdk/vectors.json`. Then teach it to every library in `sdk`, whose tests read that file.
New fields go to the end of a message, where older libraries skip them. For anything else, raise
`PROTOCOL_VERSION`.

**An icon or the banner**: change the drawings in `assets/brand` and run `bun assets/brand/render.ts`. It
makes the favicon, the app icon and the banners. The Android icons are the same drawing, copied into
`ic_launcher.xml` by hand.

**A device**: see [PROTOCOL.md](PROTOCOL.md).

New fields in saved formats need a default, so that older widgets still load. If you change the tables,
raise `SCHEMA_VERSION` in `db.rs`.
