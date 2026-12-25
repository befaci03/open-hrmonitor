<img src="../../assets/brand/logo.svg" alt="" width="88">

# HR Monitor for Android phones

For devices that cannot reach the server by themselves. Needs Android 8 or newer.

| Source | For | Delay |
| --- | --- | --- |
| Samsung Health | Galaxy Fit, and any band that syncs with Samsung Health or Health Connect | Minutes or more |
| Bluetooth heart rate sensor | Chest straps, and watches that can broadcast their heart rate | Live |

You do not need this app for a Galaxy Watch. Those have [their own](../wear/README.md).

## Install

Copy `open-hrmonitor-phone.apk` from the [downloads](https://github.com/befaci03/open-hrmonitor/releases) or from
`build/dist` to your phone, open it and allow the installation. Or,
with USB debugging on:

```sh
adb install -r build/dist/open-hrmonitor-phone.apk
```

Then open **Devices** on your dashboard, choose **Pair a device** and type the code and the server
address in the app.

## Galaxy Fit

1. In the **Galaxy Wearable** app, connect the band. In **Samsung Health**, set the heart rate
   measurement to **continuous**, or the band only measures now and then.
2. In **Samsung Health**, open **Settings**, then **Health Connect**, and allow it to write your heart
   rate. Android 13 and older need the **Health Connect** app from the Play Store for this.
3. In **HR Monitor**, pick **Samsung Health**, tap **Start sharing** and allow access to your heart rate.

The app looks for new readings regularly, but it can only see what Samsung Health already synced. Open
Samsung Health and pull down to hurry it along. On the dashboard, readings land in the history at the
time they were measured.

Widgets treat readings older than 15 seconds as offline. To show them anyway, raise **Offline after
(seconds)** in the widget, for example to 3600. Mind that your viewers then see an old number.

## Bluetooth sensors

Straps usually stay asleep until they are worn with damp electrodes. Put the sensor on, pick **Bluetooth heart rate sensor** and tap **Start sharing**. Any sensor with the
standard Bluetooth heart rate service works. If several are nearby, the strongest signal wins.

## If something does not work

- **"No answer" from the server**: open its address in the browser of the phone. See
  [Devices](../../docs/TROUBLESHOOTING.md#devices).
- **The sensor is not found**: many straps talk to one app at a time, so close the others. The phone needs
  Bluetooth on, and up to Android 11 also location.
- **Nothing arrives from Samsung Health**: check in Health Connect that Samsung Health may **write** and HR
  Monitor may **read** your heart rate.
- **It stops in the background**: exclude HR Monitor from battery optimization in the Android settings.
