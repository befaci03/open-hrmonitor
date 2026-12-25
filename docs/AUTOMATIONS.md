# Automations

When your heart does something, let something else happen. Open **Automations** on the dashboard and
start from one of the ideas there, or from scratch.

![Automations on the dashboard](images/automations.png)

## When

| | Ends |
| --- | --- |
| My heart rate goes **above** or **drops below** a limit | yes |
| My heart rate is **between** two values | yes |
| I am in an **effort zone**, or in a range of them | yes |
| I **start measuring** | yes, when you stop |
| My heart rate **jumps up** or **falls quickly**: by so many BPM within so many seconds | |
| I reach a **new high** for this session | |
| I **stop measuring** | |
| **Every few minutes** while measuring | |

Those that end can also do something **Afterwards**, such as switching the lights back.

Under **More options**:

- **Only after it held for**: ignores short peaks.
- **Pause between two runs**: keeps it from getting annoying.
- **Follow this device**: only listen to one of them.

Good to know:

- "Above 150" starts at 151 and ends at 147. These 3 BPM keep a heart rate right at the edge from
  switching things on and off all the time.
- **Afterwards** also happens when you stop measuring, or when you turn off, change or delete the
  automation while it is going on. It does not happen when the server itself is stopped.
- You stop measuring when the device says so, or after a minute without readings.
- Late readings, such as those of a Galaxy Fit, do not start anything.
- New highs do not count in the first minute, when nearly everything is one.
- With [smoothing](DASHBOARD.md#display), limits and jumps look at the smoothed value.

## Do this

![An automation in the editor](images/automation.png)

An automation can do up to 10 things, one after the other. If one fails, the others still happen, and the
Automations page shows what went wrong. **Try it now** does them right away.

### Play a widget animation

Pick a widget and the event name of an animation in it. The animation needs the speed **When another app
triggers it**, see [Animations](WIDGETS.md#animations). Widgets with code get the event through
`hrm.onEvent`.

### Switch the OBS scene, show or hide a source

1. In OBS, open **Tools**, **WebSocket Server Settings** and turn on **Enable WebSocket server**.
2. Click **Show Connect Info** and copy the password.
3. On the **Automations** page, enter it under **OBS** and choose **Save and connect**.

The address is `localhost:4455` when OBS runs on the same computer as the server. Otherwise, use the
address of the computer with OBS.

### Open a link

Calls a web address with GET, or sends content with POST. The link and the content can contain `{bpm}`,
`{min}`, `{avg}`, `{max}`, `{percent}`, `{zone}` and `{zone_name}`.

| App | |
| --- | --- |
| Streamer.bot | Turn on its HTTP server under **Servers/Clients**, choose the example and enter the name of your action. The heart rate arrives as `%bpm%`. |
| Discord | Create a webhook in the settings of a channel and paste its link |
| Home Assistant | Create an automation with a webhook trigger and paste its link |

> These links leave your computer, and whoever receives them learns your heart rate. The server calls
> the links, not your browser, so `localhost` means the computer of the server.

## Examples

| | When | Do this | Afterwards |
| --- | --- | --- | --- |
| Panic mode | Above 150 for 5 seconds | Play `panic` in a widget | |
| Red lights | In zone 5 | Call a Home Assistant webhook | Call another one |
| Jump scare | Jumps up by 25 within 15 seconds | Play `boo` in a widget, pause of 30 seconds | |
| Heart cam | I start measuring | Show a source in OBS | Hide it |
| Zen | Below 60 for 60 seconds | Switch to a calm scene | Switch back |
| Hydrate! | Every 30 minutes | Let Streamer.bot remind you in the chat | |
