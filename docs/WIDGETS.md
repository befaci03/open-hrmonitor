# Widgets

## Add one to OBS or Streamlabs

Add a **Browser** source, paste the widget link and enter the size that the editor shows below the
preview. The background is transparent unless you gave the widget one.

Two shortcuts for bots and text sources:

- `<widget link>/bpm.txt`: just the number, or nothing when offline
- `<widget link>/bpm.json`: the whole reading, or `{"bpm": null}` when offline

## Copy, move and share

**Duplicate** makes a copy with links of its own. **Save to a file** stores the design and its uploaded
pictures, but never the links, so you can share the file or **Import** it on another server. Widgets
with code can send your heart rate elsewhere, so only import those from people you trust.

## Size

In **Default** mode, enter a width and height. 0 lets the style decide. In **Custom** mode, drag the
edges of the canvas or type the size, and choose whether the elements grow along. In OBS, any size with
the same proportions looks the same.

## Your own heart

Upload a PNG, JPEG, JPEG XL, WebP, AVIF, SVG or GIF of up to 8 MB. It is stored on your server.

- GIFs keep playing at their own speed. Animations move the picture as a whole.
- JPEG XL is converted to PNG, because OBS cannot show it. Animated ones keep their first frame.
- SVGs cannot run scripts or load other files.

## Animations

Every element can have up to four, also at the same time.

**Movement**: heartbeat, pulse, wave, bounce, float, swing, shake, spin, blink, pop, or your own. Your
own movement is a list of steps that say where the element is at some point of the cycle: size,
position, turn, slant and opacity.

**Speed**:

| | |
| --- | --- |
| Once per heartbeat | One cycle per beat |
| Faster in stages | You say from which BPM it takes how long, for example 1 s from 0, 0.6 s from 100 and 0.35 s from 150 |
| Always the same speed | One fixed duration |
| When another app triggers it | Plays when the trigger link is opened |

Animations can also get stronger as your heart rate goes up. The **Animate** switch turns all of them
off.

## Trigger links

Set the speed of an animation to **When another app triggers it** and give the event a name, such as
`new-sub`. Save, then have any other app open the trigger link of the widget with that name at the end:

```sh
curl http://localhost:7373/hook/<secret>/new-sub
```

GET and POST both work, so nearly everything can do it:

- **Streamer.bot**: add the sub-action **Fetch URL** to the action that runs on a sub, raid or cheer.
- **Home Assistant**: a `rest_command` with the link.
- **OpenDeck / Stream Deck**: any action that calls a web address.

With **Hide the element until then**, it only shows up while it plays. Trigger links are separate from
widget links: they can play animations, but not read your heart rate.

## Charts

Add a **Chart** in Custom mode as a line, area, bars or heart monitor. Set how many seconds it covers,
the grid, the labels and a fixed range if you do not want it to adapt. The heart monitor is drawn from
your heart rate. It is not an ECG, since no watch hands that out.

## Widgets with code

Write HTML, CSS and JavaScript in **Custom with code**. It runs in a sandbox: it cannot reach your
account or the dashboard.

Without any JavaScript:

```html
<div class="box"><span data-hrm="bpm">--</span> BPM</div>
```

```css
.box { color: var(--zone-color); animation: beat var(--beat) infinite; }
.offline .box { opacity: 0.3; }
.alert-high .box { color: red; }
@keyframes beat { 15% { transform: scale(1.1); } }
```

| | |
| --- | --- |
| `data-hrm="bpm"` | Fills the element. Also `min`, `avg`, `max`, `zone`, `zone_name` and `percent`. |
| `--bpm`, `--beat`, `--zone-color` | Heart rate, length of one beat, color of the zone |
| `.zone-1` to `.zone-5`, `.alert-low`, `.alert-high`, `.offline` | Classes on the body |

With JavaScript:

```js
hrm.onReading((reading) => console.log(reading.bpm, reading.zone_name));
hrm.onOffline(() => console.log("gone"));
hrm.onEvent((name) => console.log("triggered:", name)); // through the trigger link
hrm.reading; // the latest one, or null
```
