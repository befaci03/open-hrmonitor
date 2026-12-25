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

The dashboard uses `/ws/live`, which has the same messages plus `devices_changed`,
`settings_changed` and `automations_changed`. It needs a signed-in session from the same origin.

## Plain HTTP

| | |
| --- | --- |
| `GET /w/{token}/bpm.json`, `GET /w/{token}/bpm.txt` | Current reading of a widget |
| `GET` or `POST /hook/{secret}/{event}` | Trigger an event: up to 32 letters, digits and dashes, and at most 20 per second |
| `GET /healthz` | Answers `ok` |

`/api` belongs to the dashboard, needs its session cookie and may change at any time.
