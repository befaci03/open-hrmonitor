# Protocol

Everything talks JSON over WebSocket. Messages are text frames with a `type`. The source of truth is
[`crates/protocol`](../crates/protocol/src/lib.rs).

The server listens on port 7373 and announces itself over mDNS as `_hrmonitor._tcp.local.`. It pings
every 15 seconds and hangs up after 40 seconds of silence. For clients that cannot see pings, such as browsers,
it also sends `{"type":"alive"}`. If you hear nothing for 40 seconds, the line is dead: connect again. Messages can be up to 128 KiB.

## Devices: `/ws/device`

The first message has to arrive within 10 seconds, and is one of these:

```json
{ "type": "pair", "code": "123456", "name": "My watch", "kind": "wear_os", "model": "SM-L310" }
{ "type": "auth", "token": "…" }
```

`kind` is `wear_os`, `tizen`, `health_connect`, `ble_strap`, `simulator` or `other`. Codes come from
**Pair a device**, work once and expire.

The server answers `pair` with a permanent token, which you use for `auth` from then on. Keep it safe:

```json
{ "type": "paired", "device_id": 1, "token": "…" }
```

It answers `auth` with:

```json
{ "type": "ready", "device_id": 1 }
```

After either one, on the same connection, send:

| Message | |
| --- | --- |
| `{"type":"hr","bpm":72}` | A live reading, from 25 to 250. The server adds the time. Repeat it even if it did not change. |
| `{"type":"hr","bpm":72,"rr":[830,841]}` | The same with the milliseconds between the latest beats, if your sensor knows them. Each one only once. The server works out the variability. |
| `{"type":"status","battery":80,"charging":false}` | Charge in percent. Send it after connecting and when it changes. |
| `{"type":"history","samples":[{"ts":1766600000000,"bpm":72}]}` | Up to 1000 past readings, with Unix time in milliseconds. Sending them twice is safe. Answered with `{"type":"ack","accepted":1}`. |
| `{"type":"idle"}` | You stopped measuring, or the watch was taken off. |

Do not queue `hr` messages while offline. Send them as `history` later, or drop them.

Errors look like `{"type":"error","code":"unauthorized","message":"…"}`:

| Code | |
| --- | --- |
| `unauthorized` | Unknown or removed token. Stop reconnecting and pair again. |
| `bad_code` | The pairing code is wrong, expired or used |
| `bad_message` | The server did not understand |
| `internal` | Try again later |

### Finding a server that moved

Routers hand out new addresses. A device can look for `_hrmonitor._tcp.local.` and ask what it finds to prove
that it is the server it was paired with, before sending its token there:

`GET /api/prove?device=1&nonce=<32 random hexadecimal digits>` answers `{"proof":"…"}`. It has to be
`hex(sha256(sha256(token) + nonce))`, with the inner hash as bytes and the nonce as text. If it is not, that
server is a stranger.

### A device in 30 lines

Save this as `device.ts` and run it with [Bun](https://bun.sh): `bun device.ts 123456`, with a code from
**Pair a device**. It remembers its token, so later runs need no code.

```ts
const tokenFile = Bun.file("token.txt");
const code = Bun.argv[2];
const hello = code
  ? { type: "pair", code, name: "My device", kind: "other", model: "Homemade" }
  : { type: "auth", token: await tokenFile.text() };

// Replace this with your sensor.
const measure = () => 80 + Math.round(Math.random() * 10);

const socket = new WebSocket("ws://localhost:7373/ws/device");
const send = (message: object) => socket.send(JSON.stringify(message));

socket.onopen = () => send(hello);
socket.onmessage = async ({ data }) => {
  const message = JSON.parse(data);
  if (message.type === "paired") await Bun.write(tokenFile, message.token);
  if (message.type === "paired" || message.type === "ready") {
    setInterval(() => send({ type: "hr", bpm: measure() }), 1000);
  }
  if (message.type === "error") {
    console.error(message.message);
    process.exit(1);
  }
};
// A real one should wait a little and connect again.
socket.onclose = () => process.exit(1);
```

## Widgets: `/ws/widget`

Start with the token, which is the last part of the widget link:

```json
{ "type": "auth", "token": "…", "inline_pictures": false }
```

`inline_pictures` sends uploaded pictures along as small PNGs, for viewers that are not browsers.

| Message | |
| --- | --- |
| `config` | How the widget looks. Sent first and after each edit. |
| `recent` | Readings of the last minutes as `points`, each with `age_ms` and `bpm` |
| `hr` | `bpm`, `zone` (1 to 5), `alert` (`low`, `high` or null), `age_ms`, `device_id`, `min`, `avg` and `max` of the session, `hrv` in milliseconds or null, and `battery` in percent or null |
| `idle` | Nobody is measuring |
| `alive` | Nothing new, but the line works |
| `event` | Another app triggered the event `name` |
| `error` | As above |

Links of a Stream Deck/OpenDeck integration work here too. They may also send
`{ "type": "signal", "name": "…" }` to start automations.

The dashboard uses `/ws/live`, which has the same messages plus `devices_changed`, `settings_changed`,
`automations_changed`, `integrations_changed` and `notice` with a `text` to show. It needs a signed-in session from the same origin.

## Integrations

For [custom integrations](INTEGRATIONS.md#custom). The token is in the link, so there is nothing to send first.
Every message is an object with a `type`. Skip types and fields that you do not know, there may be more later.

| You get | |
| --- | --- |
| `hello` | First, and again when settings change: `version` (1), the `name` of the integration, `zones`, `alert_low` and `alert_high` |
| `reading` | Everything from `hr` [above](#widgets-wswidget), plus `percent` of the maximum heart rate, `zone_name` and `zone_color` |
| `idle` | Nobody is measuring |
| `event` | An automation sent `name` and `text` |
| `pong` | Answer to `ping` |
| `error` | `message` says what was wrong. The connection stays open. |

| You send | |
| --- | --- |
| `signal` | Starts the automations that wait for `name`: up to 32 lowercase letters, digits, dashes and underscores, and at most 20 per second |
| `ping` | If you want to check the connection |

The server hangs up when the integration is deleted, switched off, set up differently or gets a new link.
Connecting again then fails with 404. Up to 20 apps can share a link.

**WebSockets**, `/ws/integration/{token}`:

| Protocol | You get | You send |
| --- | --- | --- |
| JSON | Text | Text |
| SDK | [Small binary frames](SDK.md#the-format) | The same |
| JSON+msgpack | Binary, one msgpack map per message | msgpack or JSON text |
| JSON+zlib-stream | Binary, one zlib stream for the whole connection | JSON text |

With zlib-stream, keep one inflater for as long as you are connected and feed it every message. Each of them
ends with a sync flush, so there is always a whole JSON object to read:

```python
import json, zlib
inflater = zlib.decompressobj()
def on_message(data: bytes):
    return json.loads(inflater.decompress(data))
```

**WebRTC**, `/rtc/{token}`: open a data channel, wait until the candidates are in your offer and send it with
POST. The answer comes back with status 201. Messages are JSON text on every channel you open, or
[small binary frames](SDK.md#the-format) with SDK Protocol WebRTC.

```js
const peer = new RTCPeerConnection();
peer.createDataChannel("heart").onmessage = ({ data }) => console.log(JSON.parse(data));
await peer.setLocalDescription();
while (peer.iceGatheringState !== "complete") await new Promise((done) => setTimeout(done, 50));
const response = await fetch(link, { method: "POST", body: peer.localDescription.sdp });
await peer.setRemoteDescription({ type: "answer", sdp: await response.text() });
```

This works in your own network: there is no relay for the way through a router. Browsers only let pages from
`https` or `localhost` reach a server at home.

## Plain HTTP

| | |
| --- | --- |
| `GET /w/{token}/bpm.json`, `GET /w/{token}/bpm.txt` | Current reading of a widget |
| `GET` or `POST /hook/{secret}/{event}` | Trigger an event of a widget, or send a signal of an integration: up to 32 lowercase letters, digits and dashes, and at most 20 per second |
| `GET /healthz` | Answers `ok` |

`/api` belongs to the dashboard, needs its session cookie and may change at any time.
