# Widgets

- [Add one to OBS or Streamlabs](#add-one-to-obs-or-streamlabs)
- [Default](#default)
- [Custom: the visual editor](#custom-the-visual-editor)
- [Animations](#animations)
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
| Offline after (seconds) | 15 by default. Raise it for a Galaxy Fit, whose readings arrive late. |

> Anyone with the widget link can read your current heart rate. If it was visible on stream, **Create
> new links** makes the old ones useless.

## Default

![The six styles](images/styles.png)

| Style | Natural size | |
| --- | --- | --- |
| Beating heart | 420 × 160 | Can use your own heart |
| Number only | 240 × 180 | |
| Line chart | 600 × 180 | The last minute |
| Ring gauge | 300 × 300 | Fills up towards your maximum |
| Effort zones | 480 × 170 | Name of the zone and five segments |
| Low, average, high | 520 × 170 | Can use your own heart |

A width or height of 0 picks the natural size, or the one that fits the other side.
**Accent follows the effort zone** recolors hearts, charts and gauges as you get going.

Like one, but want to move things around? Use it as a start for Custom with the button at the end of
the panel.

## Custom: the visual editor

![The visual editor](images/editor.png)

| Element | |
| --- | --- |
| Text | Words and values, see below. Any font installed on the computer that runs OBS. |
| Heart | The shape in any color, or your own picture |
| Chart | Line, filled area, bars or heart monitor, over 3 to 300 seconds |
| Ring gauge, bar gauge | Between two heart rates. An end of 0 stands for your maximum. |
| Zone segments | Five segments with the current one lit up |
| Box | A background or a line. Rounded if you like. |
| Picture | A logo, a frame, anything |

Texts can contain these values, also several at once, such as `{bpm} BPM, {zone_name}`:

| | |
| --- | --- |
| `{bpm}` | Heart rate now |
| `{min}`, `{avg}`, `{max}` | Of the [session](DASHBOARD.md#what-a-session-is) |
| `{percent}` | Of your maximum heart rate |
| `{zone}`, `{zone_name}` | 1 to 5, and its name |

The heart monitor chart is made up from your heart rate. It is not an ECG, since no watch hands that
out.

**Size of the widget**: drag the edges of the canvas, or click the background and type it.
**Resize the elements too** decides whether they grow along.

Drag to move, use the corners to resize and the round handle to rotate. Elements snap to each other.

| Key | |
| --- | --- |
| Arrows, with <kbd>Shift</kbd> | Move by 1 or 10 pixels |
| <kbd>Alt</kbd> while dragging | No snapping |
| <kbd>Shift</kbd> while resizing | Keep proportions |
| <kbd>Ctrl</kbd>+<kbd>D</kbd>, <kbd>Del</kbd> | Duplicate, delete |
| <kbd>]</kbd>, <kbd>[</kbd> | Bring forward, send back |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd>, <kbd>Ctrl</kbd>+<kbd>Y</kbd> | Undo, redo |
| <kbd>Esc</kbd> | Select nothing |
| <kbd>Ctrl</kbd>+<kbd>S</kbd> | Save |

A widget holds up to 50 elements.

## Animations

Every element can have up to four, also at the same time: a heart can beat and float.

**Movement**: heartbeat, pulse, wave, bounce, float, swing, shake, spin, blink, pop, or **My own
movement**. That one is a list of up to 20 steps. Each says where the element is at some point of the
cycle, compared to its normal place: size, position, turn, slant and opacity.

**Speed**:

| | |
| --- | --- |
| Once per heartbeat | One cycle per beat |
| Faster in stages | You say how long a cycle takes from which BPM on, in up to 10 stages |
| Always the same speed | One fixed duration |
| When another app triggers it | Plays when the trigger link is opened, see [INTEGRATIONS.md](INTEGRATIONS.md#trigger-an-animation) |

**Strength** makes the movement bigger or smaller, and **Stronger at a higher heart rate** lets it grow
with your effort.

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
| `data-hrm="bpm"` | Fills the element. Also `min`, `avg`, `max`, `zone`, `zone_name` and `percent`. |
| `--bpm`, `--beat`, `--zone-color` | Heart rate, length of one beat, color of the zone |
| `.zone-1` to `.zone-5`, `.alert-low`, `.alert-high`, `.offline` | Classes on the body |

With JavaScript:

| | |
| --- | --- |
| `hrm.onReading((reading) => …)` | Runs for each reading |
| `hrm.onOffline(() => …)` | Runs when readings stop |
| `hrm.onEvent((name) => …)` | Runs when another app opens the trigger link |
| `hrm.reading` | The latest reading, or `null` |

A reading has `bpm`, `min`, `avg`, `max`, `percent`, `zone`, `zone_name`, `zone_color` and `alert`,
which is `"low"`, `"high"` or `null`.

Errors in your code are shown below it. On stream, a broken widget stays quiet.

## Recipes

### Celebrate new subscribers

Without code. Add a **Picture** or **Text** to a Custom widget, then an animation:

1. **Movement**: Pop. **Speed**: When another app triggers it. **Event name**: `new-sub`.
2. Turn on **Hide the element until then**, and set **Repeat** to 3.
3. Press **Try it**, save, and let your bot open the trigger link with `new-sub` at the end.

### Panic mode

Without code. Add a **Heart** with two animations: **Heartbeat** once per heartbeat, and **Shake** with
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
pictures, but never the links, so you can share the file or **Import** it on another server.

Widgets with code see your heart rate and can send it elsewhere, so only import those from people you
trust. You are asked before that happens.
