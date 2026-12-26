# Connect other apps

This page is about other apps that want something from Open HR Monitor. For the other way around, such as
switching OBS scenes when your heart races, see [AUTOMATIONS.md](AUTOMATIONS.md).

There are two ways: [the links of a widget](#the-links-of-a-widget) for quick things, and
[integrations](#integrations) for apps that stay connected.

## Integrations

Add one at the bottom of the **Automations** page. Each has a link of its own, so you can switch one off or
give it a new link without touching the others.

| Type | |
| --- | --- |
| **Stream Deck/OpenDeck** | A link for your keys. Automations can play animations on them, and a key press can start an automation. |
| **Custom** | A lasting connection for your own programs. They get every reading and events from automations, and may send signals that start automations. |
| **Discord status** | Shows your heart rate below your name in Discord while you measure |

Whoever has a link can follow your heart rate. **Create a new link** locks everybody else out.

### Stream Deck/OpenDeck

1. Add the integration and choose the widget it should show.
2. Copy its link into **Widget link, all keys** in the settings of any key.
3. To start automations with a key, set **When pressed** to **Send a signal to automations** and enter a
   name. Then create an automation with **Another app sends a signal** and the same name.

### Custom

The easiest way is one of [our libraries](SDK.md), for JavaScript, Go, C#, Python, Rust and C. They keep the
connection going and hand you finished readings.

Without a library, choose one of the others. Messages are the same with every protocol, and
[PROTOCOL.md](PROTOCOL.md#integrations) lists them.

| Protocol | Good for |
| --- | --- |
| **SDK Protocol WebSockets** | [Our libraries](SDK.md), and the least traffic: 13 bytes for a reading |
| **SDK Protocol WebRTC** | Web pages with [our npm package](../sdk/npm/README.md) |
| **WebSockets JSON** | Everything else. Start here without a library. |
| **WebSockets JSON+msgpack** | Programs that already use msgpack |
| **WebSockets JSON+zlib-stream** | JSON with little traffic: a reading takes a fraction of its size |
| **WebRTC** | Web pages and games that want data channels |

**WebSockets JSON** with [Bun](https://bun.sh), or in any browser:

```js
const socket = new WebSocket("ws://localhost:7373/ws/integration/<token>");
socket.onmessage = ({ data }) => {
  const message = JSON.parse(data);
  if (message.type === "reading") console.log(`${message.bpm} BPM, ${message.zone_name}`);
  if (message.type === "event") console.log(`An automation says ${message.name}: ${message.text}`);
};
// Starts the automations that wait for the signal "boo".
socket.onopen = () => socket.send(JSON.stringify({ type: "signal", name: "boo" }));
```

Apps that can only open a link send signals with `http://localhost:7373/hook/<token>/boo`.

### Discord status

1. Create an application at [discord.com/developers](https://discord.com/developers/applications). Its name
   is what Discord shows, so call it something like "Heart rate".
2. Copy the **Application ID** from **General Information** into the integration.

Discord has to run on the same computer as the server, as an app and not in the browser. It takes a new
status every 15 seconds at most, and removes it when you stop measuring. Everyone who can see your profile
sees it.

## The links of a widget

Every widget has two links, both on its page in the dashboard:

| | Can | Cannot |
| --- | --- | --- |
| **Widget link** `/w/…` | Read your current heart rate | Change anything |
| **Trigger link** `/hook/…` | Play animations | Read your heart rate |

Treat both like passwords. The examples use `http://localhost:7373`. From another computer, use the
address of the server.

> Bots that run in the cloud, such as Nightbot or StreamElements, cannot reach a server at your home.
> Use one that runs on your computer, such as Streamer.bot, or
> [make the server reachable](SERVER.md#using-it-away-from-home).

## Read your heart rate

| | |
| --- | --- |
| `<widget link>/bpm.txt` | Just the number, or nothing when offline |
| `<widget link>/bpm.json` | Everything, or `{"bpm": null}` when offline |

```json
{ "device_id": 1, "bpm": 128, "min": 71, "avg": 104, "max": 143, "zone": 2, "alert": null, "age_ms": 420, "hrv": 42, "battery": 80 }
```

`hrv` and `battery` are `null` when your device does not send them.

Asking once per second is fine. For anything faster, listen to the
[WebSocket](PROTOCOL.md#widgets-wswidget) instead.

## Trigger an animation

Give an element an animation with the speed **When another app triggers it** and an event name, then
open the trigger link with that name at the end:

```sh
curl http://localhost:7373/hook/<secret>/new-sub
```

GET and POST both work. Names have up to 32 lowercase letters, digits, dashes and underscores. A widget
takes up to 20 events per second. Widgets with code get every event through `hrm.onEvent`.

## Streamer.bot

**Play an animation on a sub, raid or cheer**: add the sub-action **Core**, **Network**, **Fetch URL**
to the action and enter the trigger link with the event name. It also asks for a variable name, which
you will not need here.

**A `!heart` command for the chat**:

1. Create the command and an action for it.
2. Add **Fetch URL** with `<widget link>/bpm.txt` and `heartRate` as the variable name.
3. Add a sub-action that sends a chat message: `My heart is at %heartRate% BPM`.

## Home Assistant

In `configuration.yaml`:

```yaml
sensor:
  - platform: rest
    name: Heart rate
    resource: http://192.168.1.20:7373/w/<token>/bpm.json
    value_template: "{{ value_json.bpm }}"
    availability: "{{ value_json.bpm is not none }}"
    unit_of_measurement: BPM
    state_class: measurement
    scan_interval: 5

rest_command:
  heart_party:
    url: http://192.168.1.20:7373/hook/<secret>/party
```

Then turn the lights red above 150 BPM, or call `rest_command.heart_party` when the doorbell rings.

## OpenDeck and Stream Deck

The [plugin](../plugins/opendeck/README.md) shows your heart rate. With the link of a
[Stream Deck/OpenDeck integration](#stream-deckopendeck), its keys can start automations as well.

## Scripts and status bars

```sh
curl -s http://localhost:7373/w/<token>/bpm.txt
```

As a Waybar module that disappears when you are not measuring:

```json
"custom/heart": {
  "exec": "curl -s http://localhost:7373/w/<token>/bpm.txt",
  "interval": 2,
  "format": "♥ {}"
}
```

## Send a heart rate from something else

Anything that can open a WebSocket can act as a device: another watch, a game, a treadmill. See
[PROTOCOL.md](PROTOCOL.md#a-device-in-30-lines).
