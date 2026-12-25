# Put it on screen

Notes for the agent. All of these need a widget: the person opens **Widgets** on the dashboard, then **New
widget**, picks a look, saves and copies the widget link. Let them paste it themselves. You do not need to see
it.

- [OBS and Streamlabs](#obs-and-streamlabs)
- [OpenDeck](#opendeck)
- [Automations](#automations)
- [Integrations](#integrations)
- [Only the browser](#only-the-browser)

## OBS and Streamlabs

Guide: `docs/WIDGETS.md`, section "Add one to OBS or Streamlabs"

1. They add a **Browser** source and paste the link.
2. Width and height have to match what the editor shows below the preview. Otherwise it gets cut off.
3. OBS on another computer: `localhost` in the link has to become the address of the server.

Nothing to see? Widgets hide while nobody is measuring. Turn off **Hide when offline** for the test, or start
the simulator.

Remind them once: whoever sees that link on stream can read their heart rate. **Create new links** makes old
ones useless.

## OpenDeck

Guide: `plugins/opendeck/README.md`

1. Let them install `open-hrmonitor.streamDeckPlugin` in OpenDeck under **Plugins**, with **Install from file**.
   If you unpack it into the plugin folder instead, ask first, and OpenDeck needs a restart. Ask before you
   close it: they may be live.
2. They drag **Heart rate** onto a key and paste the widget link into **Widget link, all keys**.

The plugin is made for OpenDeck. Nobody has confirmed it in the official Stream Deck software.

## Automations

Guide: `docs/AUTOMATIONS.md`

Offer this when the rest works: switch the scene when their heart races, play an animation at a new high, dim
the lights. Ask what should happen and when, then guide them through **Automations** and let them press **Try it
now**.

For OBS scenes, they turn on the WebSocket server in OBS and type its password into the dashboard themselves.

## Integrations

Guide: `docs/INTEGRATIONS.md`

At the bottom of **Automations**, **Add integration** connects a Stream Deck whose keys start automations, their
own programs, or a status in Discord. For the Discord status, they create an application on Discord's website
themselves and need nothing but its ID. Never ask for a bot token: it is not needed. Tell them that everyone who
sees their profile will see their heart rate.

## Only the browser

They are done. **Live** has the current value, the chart and the zones. From other devices in the network, they
open the address that the server prints at startup.
