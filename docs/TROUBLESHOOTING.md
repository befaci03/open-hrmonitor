# If something does not work

Not sure where the problem is? Start the [simulator](../README.md#get-started). If its heart rate shows up,
the server and your widgets are fine, and the problem is on the way from your watch.

Guides for each app have their own section: [Wear OS](../android/wear/README.md#if-something-does-not-work),
[phone](../android/mobile/README.md), [Tizen](../tizen/README.md) and
[OpenDeck](../plugins/opendeck/README.md#if-something-does-not-work).

## Server

**"cannot listen on …"**: the server is already running, or another program uses the port. Pick another
one with `--bind 7374`.

**I lost the setup link**: start the server again. It prints a new one until there is an account.

**"it was written by a newer version of this program"**: you started an older `hrmonitor`. Use the newer
one, or [restore a backup](SERVER.md#backups) from before the update.

## Devices

**The device does not find the server**: type the address that **Pair a device** shows. If that fails
too, open it in the browser of your phone:

- It opens there: check the address on the device. Devices only find the server by themselves on the same
  network.
- It does not open: the firewall of the computer is in the way. Allow TCP port 7373, and UDP 5353 for the
  automatic search. For ufw, that is `sudo ufw allow 7373/tcp` and `sudo ufw allow 5353/udp`.
- Neither helps: guest networks and some mesh routers keep devices apart. Use the main network.

**The device is orange**: it is connected, but sends no heart rate. Tighten the strap, and check that measuring
was started on the watch. Some watches stop measuring when they think they were taken off.

**It does not reconnect**: watches save power by turning Wi-Fi off, and catch up as soon as it is back. After
moving the server to another address, give it a minute, or pair again if it is on another network.

**The code is refused**: codes work once, for five minutes and five guesses. Get a new one.

**The readings of my Galaxy Fit are late**: that is as good as it gets. The band only talks to Samsung
Health, which passes readings on in batches.

## Dashboard

**A warning about HTTPS or the proxy**: see [Using it away from home](SERVER.md#using-it-away-from-home).

**"Too many attempts"**: wait five minutes.

**Forgot the password**: see [Lost password](SERVER.md#lost-password).

## Widgets in OBS

**Nothing shows up**: widgets hide when nobody is measuring. Turn off **Hide when offline** to see
dashes instead. If there is still nothing, open the link in a browser, which tells you if it is no
longer valid. Links change with **Create new links**, and `localhost` only works on the computer that
runs the server.

**It is blurry or cut off**: give the browser source the size shown below the preview, and resize it
there instead of dragging it larger in the scene.

**The wrong font**: it has to be installed on the computer that runs OBS. Archivo always works.

**A trigger link does nothing**: save the widget first, and compare the event name. The answer of the
link tells whether it exists. **Animate** has to be on.

## Still stuck?

Open an issue with the output of the server and what you use. **Remove the links and tokens first**:
everything after `/w/`, `/hook/` and `setup=`.
