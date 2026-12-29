# The dashboard

## Live

The number is your heart rate right now, the chart shows how it got there. Pick a time span from 5
minutes to 7 days below it. On longer ones, the light band spans the lowest and highest reading around
each point. Below are the lowest, average and highest value of the span, and the share of readings in
each effort zone.

Point at the chart to read a value. The number turns pale when the last reading is older than 15 seconds.

**Variability** shows up for sensors that send single heartbeats, such as most chest straps. It is the RMSSD:
how much the time between two beats differs from one beat to the next, in milliseconds.

## Data

![A month in the calendar](images/data.png)

Each day shows the average, with the lowest and highest heart rate below. The bar on the right goes from lowest
to highest, with a mark at the average, and all days of a month use the same scale.

Click a day for its chart, the time in each effort zone and its sessions. A session belongs to the day it began,
also when it went on after midnight. Those shorter than a minute are left out. Each one can be downloaded as CSV
or deleted.

**Compare** puts up to four sessions on one chart, all starting at zero, with a table of the differences below.
They can be from different days.

Days older than **Keep readings for** in the settings are gone. The default is 30 days, so raise it if you want to
look back further.

## Devices

**Pair a device** shows a code that works once, for five minutes. Click a name to change it.
**Remove** locks the device out and deletes its history.

| Color | |
| --- | --- |
| Green | Measuring |
| Orange | Connected, but no heart rate arrives: the watch is off the wrist, measuring was stopped or the sensor finds nothing |
| Gray | Not connected, with the time it was last seen |

The battery shows up for devices that tell it, and turns red at 20 %.

When the connection drops, devices keep their readings and fill the gap in the history once they are back. If
the server got a new address, watches and phones look for it on the network by themselves.

When several devices measure at once, the one that started keeps the screen until it has been quiet for
10 seconds. Choose a **Preferred device** in the settings to let that one win whenever it measures. A
widget can also be tied to a single device under **Show readings from**, for example when two people
share a stream.

## Widgets

See [WIDGETS.md](WIDGETS.md).

## Automations

See [AUTOMATIONS.md](AUTOMATIONS.md).

## Settings

### Effort zones

Zones start at a percentage of your maximum heart rate. They set the colors and names everywhere.

| Zone | Starts at | With a maximum of 190 |
| --- | --- | --- |
| 1, Warm-up | | below 114 BPM |
| 2, Light | 60 % | 114 BPM |
| 3, Moderate | 70 % | 133 BPM |
| 4, Hard | 80 % | 152 BPM |
| 5, Maximum | 90 % | 171 BPM |

The common estimate for the maximum is 220 minus your age. If you know better, enter that.

### Display

**Language** has only English so far, and [yours is welcome](DEVELOPMENT.md#add-something).

**Use a color of my own** changes buttons, lines and marks on the dashboard. Widgets have their own colors.

**Smoothing** shows the average of the last few readings, which calms down a jumpy sensor. The history
and the lowest, average and highest value are not smoothed.

### Alerts

Below or above these limits, the dashboard shows a message and can play a sound, the texts of widgets
blink, and Stream Deck keys flash. Widgets with code get a class to react to instead. This is for fun and does not replace a medical device.

### History

- **Record readings** off: they are shown live and then forgotten.
- **Keep readings for (days)**: older ones are deleted within the hour. 0 keeps them forever.
- **New session after a break of (minutes)**: how long you can take the watch off until the lowest, average and
  highest value start over.
- **Download as CSV** has one line per reading: time in UTC, number and kind of the device, and BPM.

At one reading per second, a full day takes about 86,000 rows. That is fine: charts stay quick even over
30 days.

### Online

Where the [widget gallery](WIDGETS.md#copy-move-and-share) gets its widgets. The server does not load anything
from the internet for it until you add a gallery, press **Sync now** or choose how often to **Sync automatically**.
Your heart rate is never part of that.

Each entry shows whether it is up to date. **Known galleries** is [our list](../service/README.md) of good and bad
ones. It decides what happens when you add a gallery:

| | |
| --- | --- |
| Trustworthy, probably trustworthy | It is added |
| Nobody has checked it, or not trustworthy | You are warned first |
| Blocked | It cannot be added, and if you had it before, its widgets are gone from the gallery |

**Change** next to it takes another list instead of ours, from an `https://` address. Whoever runs that list then
decides all of the above, and galleries that we block may be allowed, so only do this with a list of your own or of someone
you know well. The dashboard keeps reminding you of it, and warns you before every gallery you add.
**Use our list again** goes back.

Galleries with accounts also have **Sign in**, which you only need to share widgets there. It shows a code that you enter
on the website of the gallery, so you never type its password into the dashboard.

### Account

Changing your password signs out all other browsers. **Sign out other browsers** does the same without
a new password. You stay signed in for 30 days.

## What a session is

`min`, `avg` and `max` in widgets belong to the current session. A new one starts when nothing was
measured for five minutes, or when the server restarts. The settings can change these five minutes.
