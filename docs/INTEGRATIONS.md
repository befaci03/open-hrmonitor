# Connect other apps

This page is about other apps that want something from Open HR Monitor. For the other way around, such as
switching OBS scenes when your heart races, see [AUTOMATIONS.md](AUTOMATIONS.md).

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

The [plugin](../plugins/opendeck/README.md) shows your heart rate. To trigger an animation with a key,
use any action that sends a web request to the trigger link.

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
