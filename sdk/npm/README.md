# open-hrmonitor for JavaScript

Follow a heart rate from [Open HR Monitor](https://github.com/befaci03/open-hrmonitor), live. For browsers, [Bun](https://bun.sh) and
Node.js 22 or newer, without any dependencies.

```js
import { HeartRate } from "open-hrmonitor";

const heart = new HeartRate("ws://localhost:7373/ws/integration/<token>");
heart.on("reading", ({ bpm, zoneName }) => console.log(`${bpm} BPM, ${zoneName}`));
heart.on("idle", () => console.log("Nobody is measuring."));
heart.on("event", ({ name, text }) => console.log(`An automation says ${name}: ${text}`));

// Starts the automations that wait for the signal "boo".
heart.on("connected", () => heart.signal("boo"));
```

[How to get the link](https://github.com/befaci03/open-hrmonitor/blob/HEAD/docs/SDK.md#get-a-link)

| | |
| --- | --- |
| `on(name, listener)` | Listen to `reading`, `idle`, `event`, `hello` (zones and limits), `error`, `connected` or `disconnected`. Returns a function that stops it. |
| `reading` | The latest reading, or `null` |
| `connected` | Whether there is a connection. It comes back by itself. |
| `signal(name)` | Start automations. Returns `false` without a connection. |
| `close()` | Leave for good |

## WebRTC

With **SDK Protocol WebRTC**, pass the link that starts with `http`. The rest is the same. Browsers have WebRTC
built in; elsewhere, pass one as `new HeartRate(link, { RTCPeerConnection })`.

Browsers only let pages from `https` or `localhost` reach a server at home.

## Text only

`new HeartRate(link, { text: true })` helps where binary messages do not get through.

## Install

Until it is on npm, build it from the repository:

```sh
cd sdk/npm && bun install && bun run build && bun pm pack
```

Then add the file that this makes to your project, with `bun add ./open-hrmonitor-0.1.0.tgz`.
