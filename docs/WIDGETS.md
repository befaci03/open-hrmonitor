# Widgets

- [Add one to OBS or Streamlabs](#add-one-to-obs-or-streamlabs)
- [Default](#default)
- [Custom: the visual editor](#custom-the-visual-editor)
- [Background](#background)
- [Animations](#animations)
- [Sounds](#sounds)
- [Pictures](#pictures)
- [Custom with code](#custom-with-code)
- [Recipes](#recipes)
- [Copy, move and share](#copy-move-and-share)

## Add one to OBS or Streamlabs

1. Open **Widgets**, then **New widget**. Design it, **Save**, and copy the widget link.
2. In OBS or Streamlabs, add a **Browser** source and paste the link.
3. Enter the width and height that the editor shows below the preview. Any size with the same
   proportions looks the same, and stays sharp.

The background is transparent unless you gave the widget one. Saved changes show up in OBS right away,
and the widget reconnects by itself after the server was restarted.

If OBS runs on another computer, `localhost` in the link has to be the address of the server instead.
The editor tells you which one.

| Behavior | |
| --- | --- |
| Show readings from | One device, or whichever is measuring |
| Animate | Off stops all animations |
| Hide when offline | Off shows dashes instead |
| Hold back by (seconds) | Delays the widget, for cameras and games that reach OBS late |
| Offline after (seconds) | 15 by default. Raise it for a Galaxy Fit, whose readings arrive late. |

> Anyone with the widget link can read your current heart rate. If it was visible on stream, **Create
> new links** makes the old ones useless.

## Default

![The fourteen looks](images/styles.png)

| Look | Natural size | |
| --- | --- | --- |
| Beating heart | 420 × 160 | Can use your own heart |
| Number only | 240 × 180 | |
| Line chart | 600 × 180 | The last minute |
| Ring gauge | 300 × 300 | Fills up towards your maximum |
| Effort zones | 480 × 170 | Name of the zone and five segments |
| Low, average, high | 520 × 170 | Can use your own heart |
| Speedometer | 320 × 290 | A needle, and the effort zones around it |
| Heart that fills up | 280 × 270 | Can use your own heart |
| Rolling digits | 330 × 160 | Like an old counter |
| Hospital monitor | 620 × 200 | |
| Ripples | 300 × 300 | One ring per beat |
| Row of lamps | 440 × 150 | |
| Floating hearts | 300 × 260 | |
| Card | 400 × 200 | Can use your own heart |
A width or height of 0 picks the natural size, or the one that fits the other side.
**Accent follows the effort zone** recolors hearts, charts and gauges as you get going.

Like one, but want to move things around? Use it as a start for Custom with the button at the end of
the panel.

## Custom: the visual editor

![The visual editor](images/editor.png)

| Element | |
| --- | --- |
| Text | Words and values, see below. Any font installed on the computer that runs OBS. Digits can roll. |
| Heart | The shape in any color, or your own picture. It can fill up with your heart rate. |
| Ripples | Rings that spread with each beat |
| Particles | Hearts, stars, drops and more that float in any direction, in time with your heart |
| Chart | Line, filled area, bars or heart monitor, over 3 to 300 seconds |
| Ring gauge, speedometer, bar gauge | Heart rate, lowest, average, highest, variability or battery. A bar can be a row of lamps. |
| Zone segments | Five segments with the current one lit up |
| Shape | Rectangle, circle, triangle, star, bolt and more. Can fill up too. |
| Picture | A logo, a frame, anything |

Texts can contain these values, also several at once, such as `{bpm} BPM, {zone_name}`:

| | |
| --- | --- |
| `{bpm}` | Heart rate now |
| `{min}`, `{avg}`, `{max}` | Of the [session](DASHBOARD.md#what-a-session-is) |
| `{percent}` | Of your maximum heart rate |
| `{zone}`, `{zone_name}` | 1 to 5, and its name |
| `{hrv}` | Heart rate variability in milliseconds, if your device sends single beats |
| `{battery}` | Of your device, in percent |

The heart monitor chart is made up from your heart rate. It is not an ECG, since no watch hands that
out.

**Size of the widget**: drag the edges of the canvas, or click the background and type it.
**Resize the elements too** decides whether they grow along.

Drag to move, use the corners to resize and the round handle to rotate. The buttons above the canvas
zoom, line elements up, space them evenly and turn on a grid.

The list on the left shows what lies on top of what. Drag to change the order, and use the lock and the
eye to protect or hide an element. Double-click a text on the canvas to change its words.

| Mouse and keyboard | |
| --- | --- |
| <kbd>Shift</kbd> + click, or a frame around them | Select several |
| Click again | Go to the element below |
| <kbd>Shift</kbd> while dragging | Move straight, or keep proportions at a corner |
| <kbd>Alt</kbd> while dragging | No snapping |
| Arrows, with <kbd>Shift</kbd> | Move by 1 or 10 pixels |
| <kbd>Ctrl</kbd>+<kbd>C</kbd>, <kbd>X</kbd>, <kbd>V</kbd>, <kbd>D</kbd> | Copy, cut, paste, duplicate. Pasting works in other widgets too. |
| <kbd>]</kbd>, <kbd>[</kbd>, with <kbd>Shift</kbd> | Bring forward, send back, or all the way |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd>, <kbd>Ctrl</kbd>+<kbd>Y</kbd> | Undo, redo |
| <kbd>Ctrl</kbd>+wheel, <kbd>Ctrl</kbd>+<kbd>0</kbd> | Zoom, fit into the window |
| <kbd>Del</kbd>, <kbd>Esc</kbd> | Delete, select nothing |
| <kbd>Ctrl</kbd>+<kbd>S</kbd> | Save |

A widget holds up to 50 elements.

### Show something only sometimes

**Show it** on each element decides when it is there: in some effort zones, in a range of heart rates or
effort, while measuring, during an alert, or at some battery levels. **The other way around** shows it
whenever that is not the case. The editor always shows everything and fades what would be hidden now.

## Background

A color, a gradient, a gradient from the center, a color wheel or a picture, with rounded corners and a
frame. Gradients have up to six colors and can turn slowly, and the first color can follow your effort
zone. In Custom, click **Size and background** or an empty spot of the canvas.

**Preview on** below the canvas is something else: it only shows how the widget looks over a dark or
bright scene, and is not saved.

## Animations

Every element can have up to four, also at the same time: a heart can beat and float.

**Movement**: 36 of them, from a heartbeat to a glitch. Point at one to see it. **My own movement** is a
list of up to 20 steps. Each says where the element is at some point of the cycle, compared to its normal
place: size, position, turn, slant, opacity, blur, hue and light.

**When**:

| | |
| --- | --- |
| With the heartbeat | One cycle per beat, or over several beats |
| Faster in stages | You say how long a cycle takes from which BPM on, in up to 10 stages |
| Always the same speed | One fixed duration |
| Once, when it appears | At the start, and when a condition brings the element back |
| When the number changes, when the effort zone changes | Plays each time |
| When another app triggers it | Plays when the trigger link is opened, see [INTEGRATIONS.md](INTEGRATIONS.md#trigger-an-animation) |

**Strength** makes the movement bigger or smaller, and **Stronger at a higher heart rate** lets it grow
with your effort. **More options** has the flow, a later start, playing backwards, and a range of heart
rates outside of which the animation rests.

## Sounds

Under **Behavior**, **Add sound** plays one of eight built-in sounds or your own file: with each
heartbeat, at an alert, when the zone goes up or down, when readings start or stop, or when another app
opens the trigger link. Files can be MP3, Ogg, WAV, FLAC, WebM or M4A of up to 2 MB.

Your viewers hear what the browser source plays. To hear it yourself, tick **Control audio via OBS** in
the browser source and turn on monitoring for it in the audio mixer of OBS. In a normal browser, click
the widget once, because browsers stay silent until then.

## Pictures

Upload a PNG, JPEG, JPEG XL, WebP, AVIF, SVG or GIF of up to 8 MB. It is stored on your server.

- GIFs keep playing at their own speed. Animations move the picture as a whole.
- JPEG XL is converted to PNG, because OBS cannot show it. Animated ones keep their first frame.
- SVGs cannot run scripts or load other files.
- Uploads that no widget uses are deleted after a day.

**Use a link instead** loads a picture from the internet each time. Whoever hosts it can tell when your
widget is open, and it does not show up on Stream Deck keys.

## Custom with code

Your own HTML, CSS and JavaScript, up to 100 kB each. It runs in a sandbox that cannot reach your
account, but it can load libraries, fonts and pictures from the internet.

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
| `data-hrm="bpm"` | Fills the element. Also `min`, `avg`, `max`, `zone`, `zone_name`, `percent`, `hrv` and `battery`. |
| `--bpm`, `--beat`, `--zone-color` | Heart rate, length of one beat, color of the zone |
| `.zone-1` to `.zone-5`, `.alert-low`, `.alert-high`, `.offline` | Classes on the body |

With JavaScript:

| | |
| --- | --- |
| `hrm.onReading((reading) => …)` | Runs for each reading |
| `hrm.onOffline(() => …)` | Runs when readings stop |
| `hrm.onEvent((name) => …)` | Runs when another app opens the trigger link |
| `hrm.reading` | The latest reading, or `null` |

A reading has `bpm`, `min`, `avg`, `max`, `percent`, `zone`, `zone_name`, `zone_color`, `hrv`, `battery` and
`alert`, which is `"low"`, `"high"` or `null`.

Errors in your code are shown below it. On stream, a broken widget stays quiet.

## Recipes

### Celebrate new subscribers

Without code. Add a **Picture** or **Text** to a Custom widget, then an animation:

1. **Movement**: Pop. **When**: When another app triggers it. **Event name**: `new-sub`.
2. Turn on **Hide the element until then**, and set **Repeat** to 3.
3. Press **Try it**, save, and let your bot open the trigger link with `new-sub` at the end.

### Panic mode

Without code. Add a **Heart** with two animations: **Heartbeat** with the heartbeat, and **Shake** with
**Faster in stages**. For the second one, turn on **Stronger at a higher heart rate**.

### Glowing edges

Paste these into **Custom with code** and make the widget as large as your scene. The edges of the
screen start to glow in zone 3 and pulse with your heart.

```html
<!-- recipe: glow -->
<div class="glow"></div>
```

```css
/* recipe: glow */
.glow {
  position: fixed;
  inset: 0;
  opacity: 0;
  box-shadow: inset 0 0 160px 20px var(--zone-color);
  transition: opacity 1s;
}
.zone-3 .glow { opacity: 0.35; }
.zone-4 .glow { opacity: 0.6; animation: glow var(--beat) infinite; }
.zone-5 .glow { opacity: 0.9; animation: glow var(--beat) infinite; }
@keyframes glow { 50% { opacity: 0.25; } }
```

### A mood that follows your pulse

```html
<!-- recipe: mood -->
<div id="mood">😴</div>
```

```css
/* recipe: mood */
#mood { font-size: 120px; line-height: 160px; text-align: center; }
```

```js
// recipe: mood
const moods = ["😌", "🙂", "😅", "🥵", "💀"];
const mood = document.getElementById("mood");
hrm.onReading((reading) => { mood.textContent = moods[reading.zone - 1]; });
hrm.onOffline(() => { mood.textContent = "😴"; });
```

### Announce a new record

Shows a banner for five seconds whenever you beat the highest heart rate of the session. It stays quiet
for the first minute, when nearly every reading is a record.

```html
<!-- recipe: record -->
<div id="record">New record: <b data-hrm="max"></b> BPM</div>
```

```css
/* recipe: record */
#record {
  padding: 20px;
  border-radius: 16px;
  color: white;
  background: #d01f3c;
  font: 700 36px Archivo, sans-serif;
  text-align: center;
  opacity: 0;
  transition: opacity 0.4s;
}
#record.show { opacity: 1; }
```

```js
// recipe: record
const banner = document.getElementById("record");
const quietUntil = Date.now() + 60_000;
let best = 0;
let timer;
hrm.onReading(({ max }) => {
  if (max > best && Date.now() > quietUntil) {
    banner.classList.add("show");
    clearTimeout(timer);
    timer = setTimeout(() => banner.classList.remove("show"), 5000);
  }
  best = max;
});
```

## Copy, move and share

**Duplicate** makes a copy with links of its own. **Save to a file** stores the design and its uploaded
pictures and sounds, but never the links, so you can share the file or **Import** it on another server.

**Gallery** has widgets that other people made. Choose where they come from under
[Settings, Online](DASHBOARD.md#online), starting with the official gallery. **Add to my widgets** makes a copy that
you can change however you like. **Share in a gallery**, on the page of a widget, sends yours to a gallery that
takes them. Some galleries, such as the official one, want you to sign in for that: the dashboard shows a code that
you enter on the website of the gallery. Only the design and its files are sent. You can also [run your own](../gallery-srv/README.md).

Widgets with code see your heart rate and can send it elsewhere, so only import those from people you
trust. You are asked before that happens.
