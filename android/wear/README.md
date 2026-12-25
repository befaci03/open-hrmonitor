<img src="../../assets/brand/logo.svg" alt="" width="88">

# HR Monitor for Galaxy Watch

For Galaxy Watch 4 and newer (4, 5, 6, 7, 8, FE and Ultra) and other watches with Wear OS. Is your
watch older? The Galaxy Watch from 2018, Active, Active2 and Watch3 need the
[Tizen app](../../tizen/README.md) instead.

The app is not in the Play Store, so you install it from your computer. It takes about ten minutes,
once.

## What you need

- The app, `open-hrmonitor-watch.apk`, from the
  [downloads](https://github.com/befaci03/open-hrmonitor/releases). [Building the project](../../README.md#build) puts it in
  `build/dist`.
- `adb` on your computer. It is part of the
  [Android platform tools](https://developer.android.com/tools/releases/platform-tools), and of the
  Android SDK, in `platform-tools`.
- The watch and the computer on the same Wi-Fi network.

## 1. Unlock developer options

On the watch:

1. Open **Settings**, then **About watch**, then **Software information**.
2. Tap **Software version** quickly about five times, until it says that developer mode is on.

## 2. Turn on wireless debugging

1. Make sure the watch uses Wi-Fi: **Settings**, **Connections**, **Wi-Fi**. With a phone nearby,
   watches like to switch it off, so set it to stay on for now.
2. Go back to **Settings** and open **Developer options** at the very bottom.
3. Turn on **ADB debugging**, then **Wireless debugging**, and confirm.

## 3. Connect your computer

1. In **Wireless debugging**, tap **Pair new device**. The watch shows a pairing code, an address and
   a port.
2. On the computer, use that address and port:

   ```sh
   adb pair 192.168.1.50:37123
   ```

   Type the pairing code when asked.
3. Go back one screen on the watch. **Wireless debugging** shows an address with a **different port**.
   Connect to that one:

   ```sh
   adb connect 192.168.1.50:41567
   ```

`adb devices` should now list your watch.

## 4. Install

```sh
adb -s 192.168.1.50:41567 install -r build/dist/open-hrmonitor-watch.apk
```

**HR Monitor** is now among the apps on the watch.

## 5. Pair with your server

1. Start the server and open **Devices** on your dashboard, then **Pair a device**.
2. On the watch, open **HR Monitor** and tap **Pair**.
3. Type the 6-digit code. The app usually finds the server by itself. If it does not, type the address
   of your computer, for example `192.168.1.20`.
4. Tap **Pair**, then **Start**, and allow access to your heart rate. Notifications are optional.

It keeps sending while the screen is off or another app is open. Tap **Stop** when you are done.

## 6. Clean up

Turn off **Wireless debugging** and **ADB debugging** again. They drain the battery, and nobody else on
your network needs that door open.

## Settings

| | |
| --- | --- |
| Send every … s | Tap to change. Longer uses less battery. |
| Start when opened | Starts sending as soon as you open the app |
| Keep screen on | Handy to keep an eye on it, hard on the battery |
| Pause when taken off | Shows as offline instead of sending nonsense |
| Use Wi-Fi directly | Skips the connection through your phone. Turn it on if the watch cannot reach the server or lags. |

## If something does not work

**"Server not reachable" or "No answer from that address"**
- Turn on **Use Wi-Fi directly**, and check that the watch is on the same network as the computer. Guest
  networks often keep devices apart.
- Open `http://<address>:7373` in the browser of your phone. If that fails too, it is the firewall of
  the computer: allow TCP port 7373.
- The server has to listen on the network. `--bind 127.0.0.1:7373` keeps everyone else out.
- Type `http://` in front if your computer has a name like `pc.example.com` and no HTTPS. Without it, the
  app insists on encryption for anything that looks like the internet.

**"Looking for a pulse" does not go away**: wear the watch a little tighter, a finger's width above
the wrist bone, and clean the sensor.

**"Allow access to sensors in the watch settings"**: open **Settings**, **Apps**, **HR Monitor**,
**Permissions** on the watch and allow it.

**It stops after a while**: turn off **Power saving** on the watch, and exclude HR Monitor from battery
optimization if your watch offers that.

**`adb install` says `INSTALL_FAILED_UPDATE_INCOMPATIBLE`**: the installed app was signed with another
key. Remove it with `adb uninstall io.github.befaci03.hrmonitor.wear`, install again and pair again.

**`adb pair` fails**: the code and port change each time you open **Pair new device**, so use the ones
on the screen right now.

## Build only this app

```sh
cd android
ANDROID_HOME=~/Android/Sdk ./gradlew :wear:assembleRelease
```

The result is `android/wear/build/outputs/apk/release/wear-release.apk`.
