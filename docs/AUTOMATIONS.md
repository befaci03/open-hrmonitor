# Automations

When your heart does something, let something else happen. Open **Automations** on the dashboard and
start from one of the ideas there, or from scratch.

![Automations on the dashboard](images/automations.png)

## When

| | Ends |
| --- | --- |
| My heart rate goes **above** or **drops below** a limit | yes |
| My heart rate is **between** two values | yes |
| My heart rate is **exactly** a value | |
| My heart rate **jumps up** or **falls quickly**: by so many BPM within so many seconds | |
| My heart rate **stays steady**: within so many BPM for so many seconds | yes |
| I am in an **effort zone**, or in a range of them | yes |
| I reach a **harder zone** or drop to an **easier** one | |
| I spent **some time in a zone**, counted over the whole session | |
| I **start measuring** | yes, when you stop |
| I **stop measuring** | |
| I reach a **new high** or a **new low** for this session | |
| **Every few seconds or minutes** while measuring | |
| After **a number of heartbeats** | |
| My **variability** drops below or goes above a limit | yes |
| The **battery** of my device is below a limit | yes |
| My device **connects** | yes, when it disconnects |
| My device **disconnects** | |
| **Another app sends a signal**, see [Integrations](INTEGRATIONS.md#integrations) | |

Those that end can also do something **Afterwards**, such as switching the lights back.

Under **More options**:

- **Only after it held for**: ignores short peaks.
- **Pause between two runs**: keeps it from getting annoying.
- **Only from** and **Only up to**: runs only while your heart rate is in this range. Good for "every 30
  seconds, but only above 140".
- **Chance**: 25 percent means that it runs about one time in four.
- **At most per session**: stops after that many runs until you start measuring again.
- **Follow this device**: only listen to one of them.

Good to know:

- "Above 150" starts at 151 and ends at 147. These 3 BPM keep a heart rate right at the edge from
  switching things on and off all the time.
- **Afterwards** also happens when you stop measuring, or when you turn off, change or delete the
  automation while it is going on. It does not happen when the server itself is stopped.
- You stop measuring when the device says so, or after a minute without readings.
- Late readings, such as those of a Galaxy Fit, do not start anything.
- New highs and lows do not count in the first minute, when nearly everything is one.
- Variability needs a sensor that sends single heartbeats, such as a chest strap.
- With [smoothing](DASHBOARD.md#display), limits and jumps look at the smoothed value.

## Do this

![An automation in the editor](images/automation.png)

An automation can do up to 10 things, one after the other. If one fails, the others still happen, and the
Automations page shows what went wrong. **Try it now** does them right away. With **When there are
several**, it can also do just one of them, by chance or taking turns.

Texts, links and contents can contain `{bpm}`, `{min}`, `{avg}`, `{max}`, `{percent}`, `{zone}`,
`{zone_name}`, `{hrv}` and `{battery}`. The last two are 0 when your device does not send them, and all of them are 0 when nobody has measured yet.

### Play a widget animation

Pick a widget and the event name of an animation in it. The animation needs the speed **When another app
triggers it**, see [Animations](WIDGETS.md#animations). Widgets with code get the event through
`hrm.onEvent`.

### Show a message on the dashboard

Appears on every open dashboard.

### Switch another automation on or off

Let one automation arm another, such as "start measuring" for one that you only want during a session.

### Wait a moment

Up to 5 minutes. Only what comes next in the same list has to wait. **Try it now** waits 2 seconds at most.

### Control OBS

Switch the scene, show, hide, mute or unmute a source, change its text, turn a filter on or off, record,
stream, save a replay, or start the virtual camera. To save a replay, start the replay buffer first.

1. In OBS, open **Tools**, **WebSocket Server Settings** and turn on **Enable WebSocket server**.
2. Click **Show Connect Info** and copy the password.
3. On the **Automations** page, enter it under **OBS** and choose **Save and connect**.

The address is `localhost:4455` when OBS runs on the same computer as the server. Otherwise, use the
address of the computer with OBS.

### Send an HTTP request

Calls a web address with GET, POST, PUT, PATCH or DELETE. Add **Headers** if the other side wants a key.

| App | |
| --- | --- |
| Streamer.bot | Turn on its HTTP server under **Servers/Clients**, choose the example and enter the name of your action. The heart rate arrives as `%bpm%`. |
| ntfy | Choose the example and enter your topic to get a message on your phone |
| Home Assistant | Create an automation with a webhook trigger and paste its link |

> These links leave your computer, and whoever receives them learns your heart rate. The server calls
> the links, not your browser, so `localhost` means the computer of the server.

### Post to Discord

In Discord, open the settings of a channel, then **Integrations**, **Webhooks**, and paste the link of a new
one. The message can come on a card in the color of your effort zone. Mentions such as `@here` only ping
people without the card.

### Send to an integration

Sends an event with a name and a text to an app that is connected as an
[integration](INTEGRATIONS.md#integrations). Keys of a Stream Deck play the animations with that event name.

## Examples

| | When | Do this | Afterwards |
| --- | --- | --- | --- |
| Panic mode | Above 150 for 5 seconds | Play `panic` in a widget | |
| Red lights | In zone 5 | Call a Home Assistant webhook | Call another one |
| Jump scare | Jumps up by 25 within 15 seconds | Play `boo` in a widget, pause of 30 seconds | |
| Heart cam | I start measuring | Show a source in OBS | Hide it |
| Zen | Below 60 for 60 seconds | Switch to a calm scene | Switch back |
| Clip it | Jumps up by 25 within 15 seconds | Wait 5 seconds, save the replay in OBS | |
| Roulette | Every 45 seconds, only from 130 | One of three animations by chance | |
| Charge me | Battery below 20 % | Show a message on the dashboard | |
| Hydrate! | Every 30 minutes | Let Streamer.bot remind you in the chat | |
