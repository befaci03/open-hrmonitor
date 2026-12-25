# Connect a device

Notes for the agent. The steps themselves are in the guides named at the start of each section.

**Pairing is the same everywhere.** On the dashboard, the person opens **Devices**, then **Pair a device**.
The code works once, for five minutes and five guesses, so ask for it only when the device is ready for it.
The dialog also shows the address to type if the device does not find the server by itself. `localhost`
never works on a watch or phone.

- [Simulator](#simulator)
- [Wear OS](#wear-os)
- [Tizen](#tizen)
- [Galaxy Fit](#galaxy-fit)
- [Bluetooth sensor](#bluetooth-sensor)
- [Anything else](#anything-else)

## Simulator

The person gives you the code from **Pair a device**. Then you run:

```sh
build/dist/hrm-simulator --code 123456
```

It runs until you stop it, so start it in the background. It counts as a device, so stop it before the real
one takes over, and remove it under **Devices** in the end.

## Wear OS

Guide: `android/wear/README.md`

You need `open-hrmonitor-watch.apk` and `adb`. The person taps on the watch, you type.

1. Let them turn on developer options, **ADB debugging** and **Wireless debugging** (parts 1 and 2 of the
   guide). The watch has to stay on Wi-Fi. That is the step where most people get stuck.
2. Let them open **Pair new device** and keep that screen open. Ask for the code, the address and the port.
   You can pass the code along, so nobody has to type into your terminal:

   ```sh
   adb pair <address>:<pairing port> <code>
   ```

3. The port to connect to is **another one**, on the screen before. `adb mdns services` often lists it as
   `_adb-tls-connect`, which saves them reading it out.

   ```sh
   adb connect <address>:<port>
   adb devices
   ```

4. Install it, always with `-s`, because a phone or an emulator may be connected as well:

   ```sh
   adb -s <address>:<port> install -r build/dist/open-hrmonitor-watch.apk
   ```

   Ask before you use `adb uninstall` to get around a signature error. It removes the pairing too.
5. Open the app for them, then let them tap **Pair**, type the code, tap **Start** and allow the sensor:

   ```sh
   adb -s <address>:<port> shell am start -n io.github.befaci03.hrmonitor.wear/.MainActivity
   ```

6. When it works, run `adb disconnect <address>:<port>` and let them turn off both kinds of debugging.

No live value? Check in this order: worn tightly enough, sensor allowed, **Use Wi-Fi directly** turned on,
firewall.

## Tizen

Guide: `tizen/README.md`

Prepare them first: this takes an hour rather than ten minutes. It needs Tizen Studio, a free Samsung account
and a certificate for that one watch, and most of it is clicking in windows that you cannot see. Nobody has
confirmed this app on a real watch yet, so say that too.

- They sign in to Samsung and choose the password of the certificate themselves. You need neither, only the
  **name** of the certificate profile.
- The watch has to be connected with `sdb` while the certificate is made, or its ID is missing and the
  installation fails later.
- Tizen watches never find the server by themselves. Let them type the address.
- Remind them to back up the certificate.

## Galaxy Fit

Guide: `android/mobile/README.md`, section "Galaxy Fit"

The band cannot run apps and has no live readings for others. Everything goes band, Samsung Health, Health
Connect, HR Monitor, so check it in that order.

1. Install `open-hrmonitor-phone.apk`. With a cable and USB debugging you can use `adb -s <id> install -r`.
   Without, they copy the file to the phone and open it.
2. Pair the app with the server.
3. **Before** they tap **Start sharing**: is the heart rate measured continuously in Samsung Health, and may
   Samsung Health write to Health Connect?
4. Let them open Samsung Health and pull down, to get a first batch over.

**Check** in the history on the dashboard, not at the big live number: readings land at the time they were
measured, and older than 15 seconds counts as offline. If they want a widget anyway, raise **Offline after
(seconds)** in it, and tell them that viewers then see an old number.

## Bluetooth sensor

Guide: `android/mobile/README.md`, section "Bluetooth sensors"

1. Install and pair the phone app as above.
2. The strap has to be **worn**, with damp electrodes. Lying on the desk, most are asleep.
3. Close other apps that use it. Many straps talk to one app at a time.
4. Pick **Bluetooth heart rate sensor**, then **Start sharing**.

A watch from another brand works the same way if it can broadcast its heart rate over Bluetooth, often called
"broadcast heart rate" in its settings. The phone has to stay near the sensor.

## Anything else

Be honest: there is no app for Apple Watch, Fitbit and others in this repository. What may work:

- **It can broadcast over Bluetooth**: use the phone app, see above.
- **It syncs to Health Connect on Android**: use the phone app with **Samsung Health** as the source. Late,
  like a Galaxy Fit.
- **It has an API or they can write code**: `docs/PROTOCOL.md` explains how to send readings, and it takes
  only a few lines. Offer to write it with them.

Do not promise that a model works because its brand does. Try it, or say that you do not know.
