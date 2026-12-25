<img src="../../assets/brand/logo.svg" alt="" width="88">

# OpenDeck plugin

Shows your heart rate on the keys and dials of a Stream Deck, with
[OpenDeck](https://github.com/nekename/OpenDeck).

![Keys drawn by the plugin](../../docs/images/keys.png)

## Install

[Download](https://github.com/befaci03/open-hrmonitor/releases) `open-hrmonitor.streamDeckPlugin` or
[build the project](../../README.md#build), then in OpenDeck open **Plugins**, choose **Install from file**
and pick that file. After a build it is in `build/dist`. Do the same to update it.

You can also unpack that file, which is a zip archive, into the plugin folder and restart OpenDeck. On
Linux the folder is `~/.config/opendeck/plugins`.

## Set up

1. In the dashboard, open a widget and copy its link. The plugin reads your heart rate through it.
2. Drag an action to a key and paste the link into **Widget link, all keys**. That is it for all keys.
   Fill in **This key only** to give one key another widget.

## Heart rate

Made for small keys, independent of how the widget looks.

| | |
| --- | --- |
| Style | Beating heart, ring gauge, bar gauge, line chart or number only |
| Value | Now, average, highest or lowest of the session, effort zone, percent of maximum |
| Text and lines | Size, weight and width of the number, label, line thickness, chart time span, start and end of gauges |
| Colors | Text, accent and background, or the color of the effort zone for the last two |
| Motion and alerts | Beat with your heart, flash above or below limits you set |
| When offline | Dashes, the last reading, or your own message, after a delay you choose |
| When pressed | Show the next value, open the widget, the dashboard or a link, start an automation, or nothing |

On a Stream Deck +, the action also works on the dials. Turn one to go through the values.

## Web widget

Mirrors a widget from the dashboard, so changes there show up here right away. Choose to show all of
it or to fill the key and crop, then zoom as you like. Square canvases such as 300 × 300 fit best.

Keys are drawn by the plugin and not by a browser, so:

- Widgets written with code show their **Default** look.
- Uploaded pictures work, but GIFs stand still. Pictures from a link are left out.
- Motion runs at up to 10 pictures per second.

## If something does not work

- **The actions are missing**: restart OpenDeck.
- **The key only shows dashes**: nobody is measuring, or the link is wrong. Select the key: its settings
  say at the top whether the plugin is connected.
- **It worked until you created new links**: paste the new one into **Widget link, all keys**.
- **OpenDeck runs on another computer**: `localhost` in the link has to be the address of the server.
- **Something else**: the log of the plugin is in the log folder, which you can open in the settings of
  OpenDeck. On Linux, that is `~/.local/share/opendeck/logs/plugins`. Remove links before you share it.

## Other platforms

The build includes the plugin for your own system only. To pack more, set up the linkers and list the
targets:

```sh
cmake --preset default "-DHRM_OPENDECK_TARGETS=x86_64-unknown-linux-gnu;x86_64-pc-windows-gnu"
```
