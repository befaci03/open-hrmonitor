# Protocol

Everything talks JSON over WebSocket. Messages are text frames with a `type`. The source of truth is
[`crates/protocol`](../crates/protocol/src/lib.rs).

The server listens on port 7373 and announces itself over mDNS as `_hrmonitor._tcp.local.`. It pings
every 20 seconds and hangs up after 60 seconds of silence. Messages can be up to 128 KiB.

## Devices: `/ws/device`

The first message has to arrive within 10 seconds, and is one of these:

```json
{ "type": "pair", "code": "123456", "name": "My watch", "kind": "wear_os", "model": "SM-L310" }
{ "type": "auth", "token": "…" }
```

`kind` is `wear_os`, `tizen`, `health_connect`, `ble_strap`, `simulator` or `other`. Codes come from
**Pair a device**, work once and expire. Pairing answers with a permanent token. Keep it safe:

```json
{ "type": "paired", "device_id": 1, "token": "…" }
{ "type": "ready", "device_id": 1 }
```

From then on, send:

| Message | |
| --- | --- |
| `{"type":"hr","bpm":72}` | A live reading, from 25 to 250. The server adds the time. Repeat it even if it did not change. |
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
| `hr` | `bpm`, `zone` (1 to 5), `alert` (`low`, `high` or null), `age_ms`, `device_id`, and `min`, `avg` and `max` of the session |
| `idle` | Nobody is measuring |
| `event` | Another app triggered the event `name` |
| `error` | As above |

The dashboard uses `/ws/live`, which has the same messages plus `devices_changed` and
`settings_changed`. It needs a signed-in session from the same origin.

## Plain HTTP

| | |
| --- | --- |
| `GET /w/{token}/bpm.json`, `GET /w/{token}/bpm.txt` | Current reading of a widget |
| `GET` or `POST /hook/{secret}/{event}` | Trigger an event: up to 32 letters, digits and dashes, and at most 20 per second |
| `GET /healthz` | Answers `ok` |

`/api` belongs to the dashboard, needs its session cookie and may change at any time.
