<img src="../assets/brand/logo.svg" alt="" width="88">

# HR Monitor for Tizen watches

For the Galaxy Watch from 2018, Watch Active, Active2 and Watch3, and for Gear watches with a heart
rate sensor and Tizen 2.3.1 or newer. Galaxy Watch 4 and newer need the
[Wear OS app](../android/wear/README.md).

Samsung no longer takes apps for these watches into its store, so you sign and install it yourself.
That needs a free Samsung account and some patience.

> This app has only been tested against a simulated watch so far. If yours disagrees, please open an
> issue with the model and Tizen version.

## 1. Prepare the computer

1. Install [Tizen Studio](https://developer.tizen.org/development/tizen-studio/download).
2. In its Package Manager, install the **Wearable** tools for your Tizen version. In the **Extension
   SDK** tab, install **Samsung Certificate Extension** and **Samsung Wearable Extension**.

## 2. Prepare the watch

1. Open **Settings**, **About watch**, **Software** and tap **Software version** about five times.
2. In **About watch**, turn on **Debugging**.
3. Connect the watch to the same Wi-Fi as the computer and look up its address in the Wi-Fi settings.
4. Connect, and accept the question on the watch:

   ```sh
   ~/tizen-studio/tools/sdb connect 192.168.1.50:26101
   ```

## 3. Create a certificate

A watch only accepts apps that were signed for that very watch.

1. In Tizen Studio, open **Tools**, **Certificate Manager** and add a profile of type **Samsung**, for
   **Mobile / Wearable**.
2. Sign in with your Samsung account. Keep the watch connected, so that its ID (DUID) is filled in.
3. Remember the name of the profile, and back up the certificate. Without it you cannot update the app,
   only remove it and install it anew.

## 4. Build and install

```sh
cmake --preset default -DHRM_TIZEN_PROFILE=<name of the profile>
cmake --build --preset default --target tizen
~/tizen-studio/tools/ide/bin/tizen install -n <file>.wgt -- build/dist
```

If CMake does not find Tizen Studio, set `TIZEN_STUDIO` to its folder.

Prefer clicking? Import `build/dist/tizen` into Tizen Studio as a Tizen project and choose **Run As**,
**Tizen Web Application**.

## 5. Pair

Open **HR Monitor**, tap **Pair** and type the server address and the code from **Devices** on your
dashboard. Tizen watches cannot find the server by themselves. Then tap **Start** and allow access to
the sensor.

Turn off **Debugging** on the watch when you are done.
