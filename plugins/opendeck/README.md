# OpenDeck plugin

Shows your heart rate on the keys and dials of a Stream Deck, with
[OpenDeck](https://github.com/nekename/OpenDeck).

## Install

[Build the project](../../README.md#build), then in OpenDeck open **Plugins**, choose to install from a
file and pick `build/dist/open-hrmonitor.streamDeckPlugin`.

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
| When pressed | Show the next value, open the widget, the dashboard or a link, or nothing |

## Web widget

Mirrors a widget from the dashboard, so changes there show up here right away. Choose to show all of
it or to fill the key and crop, then zoom as you like. Square canvases such as 300 × 300 fit best.

Keys are drawn by the plugin and not by a browser, so:

- Widgets written with code show their **Default** look.
- Uploaded pictures work, but GIFs stand still. Pictures from a link are left out.
- Motion runs at up to 10 pictures per second.

## Other platforms

The build includes the plugin for your own system only. To pack more, set up the linkers and list the
targets:

```sh
cmake --preset default "-DHRM_OPENDECK_TARGETS=x86_64-unknown-linux-gnu;x86_64-pc-windows-gnu"
```
