# OpTermix for Android (0.11.0)

The app shows the spaces, agents and machines of **your own OpTermix Hub** on a phone or tablet, lets
you watch a terminal live, take control and type, and tells you when a coding agent waits for
you. It talks to your Hub and to nothing else: there is no account and no service in between.

Status: built and tested on a Samsung Galaxy Tab A8 (Android 14, 64-bit) and, after 0.11.0, on a
Samsung Galaxy J8 phone (Android 10, 32-bit).

## What you need

- Android 10 or later, on a 64-bit or a 32-bit ARM device (from the version after 0.11.0;
  0.10.0 and 0.11.0 need Android 13 and a 64-bit device).
- OpTermix Hub 0.10.0 or later, reachable from the device over **https** (0.11.0 for the pairing
  QR code).
- On the Hub: phones are off until you turn them on, in two places:
  1. the Hub is started with `REA_HUB_MOBILE=1` (in the CasaOS app's settings, or your
     `docker run` / compose file);
  2. in the web app, **Settings › Server connection › Allow phones and tablets** (asks for your
     password).

## Install

Download `OpTermix-<version>.apk` from the release page on the device and open it. Android asks
once whether the browser (or Files) may install apps: allow it for this install. The app is not
on Google Play yet.

## Pair the device

1. In the Hub's web app open **Pair a device** and open a pairing window. It shows a code, and
   beside it the same code as a **QR code** (from Hub 0.11.0).
2. In the app tap **Scan the QR code on the Hub** and point the camera at it (Android asks for
   the camera then; the picture is read on the device and not kept). The address and the code
   are filled in. Or type the Hub's address (`https://…`) and the code. Give the device a name
   and press **Pair this device**.
3. Both screens now show a **fingerprint** (16 characters, in four groups of four). Compare them.
4. In the web app tick "The phone shows the same fingerprint" and press **Approve device**.

A scanned code also names your Hub's key: the app then pairs only with the Hub that has it, so a
false address gets nothing. A typed code cannot do that, so check the address you type.

The device makes a key that stays inside its secure hardware. No password or token is stored on
it. The Hub's own key is remembered at pairing: if the address later answers as another Hub, the
app refuses it and sends it nothing.

## Use it

The app has four tabs, at the bottom of a phone and down the left edge of a tablet held sideways
(there the lists stay on the left and the open terminal is on the right):

- **Spaces** lists every machine's spaces, live, and the terminals that are in no space. A dot
  says what the agent in it is doing (amber: it waits for you, blue: working, green: finished).
  A tap opens the terminal; the other terminals of the same space are tabs above it.
- **Agents** shows the agents that wait for you first (below), then every other agent the Hub
  sees with what it is doing.
- **Machines** shows what the Hub reaches and whether each is online, and this device.
- **Settings** shows the Hub and whether it proves its key right now, **Synchronization**
  (whether the lists are current, **Sync now**, and what syncs with the Hub and what never does),
  notifications, **Get the apps** (OpTermix for Windows, Linux and Android from the project's
  release page, and your Hub's web app), and **Forget this Hub**.

In a terminal:

- **A terminal** opens for watching. **Take control** (the bar at the bottom) lets this device
  type; the header says who controls it otherwise. **Release** gives control back, and so does
  leaving the terminal or the app.
- **Typing.** `Line`: type a line and press Send (it adds Enter). `Direct`: every key goes to the
  terminal as you press it, which is what full-screen programs (vim, htop) need; it is the
  default when a keyboard is attached. The keys row has Esc, Tab, Ctrl, arrows, Home, End and
  the like. Nothing you type is kept to be sent later: without a connection it is not sent.
- **Needs you.** When an agent wants permission, has a question, needs a sign-in, stopped with an
  error or finished, the Agents tab shows a card with the agent's own words and a badge counts
  them; Spaces says it in one line, and the terminal itself shows the words above its keys.
  **Open terminal** goes there; answer after taking control. "Mark seen" clears a finished one.

## Notifications

In the app: **Settings › Notifications**. Android 13 and later ask for the notification
permission; Android 10 to 12 have none to ask for (there the system's own switch for the app's
notifications decides, and it is on unless you turned it off). While this is on, the app keeps
one connection to your Hub open in the background, and Android shows that it runs.

- A notification says which agent waits and for what. On a locked screen it says only
  "An agent needs you".
- It has no buttons. Tapping it opens that terminal.
- Android may delay notifications while the device sleeps. **Battery settings** on the same card
  opens the system screen where you can let OpTermix run unrestricted.
- The connection uses little data (about 0.4 MB a day of content; measured on the test tablet).

## On Android 10, 11 and 12

- **Screenshots of the app are blocked.** The app keeps terminals out of the list of recent
  apps. Android 13 has a setting for exactly that; older versions only know "this window is
  secure", which hides it from the recent-apps list and from screenshots and screen recording
  alike.
- The key the device makes must be inside its secure hardware, as on newer versions. Android 10
  and 11 report only that it is, not which kind; the web app then shows the key as "Device
  hardware (Android Keystore)", never as "Secure chip". A device that can only keep the key in
  software is refused.
- Everything else is the same app.

## If the device is lost, or you stop using it

- Lost: in the web app, **Settings › My devices › Revoke**. It is cut off at once.
- Not needed any more: in the app, **Settings › Forget this Hub**. The device tells the Hub to remove
  it and deletes its key.
- A paired device that is not used for 90 days lapses by itself.

## What it does not do (0.11.0)

- No Approve/Deny buttons: you answer an agent in its terminal. No sign-in with a user name and
  password: a device is paired with a code (typed, or scanned as a QR code) and approved by you.
- Agents are not started from the app, and machines are not added from it.
- No changes to the workspace (new tabs, splits), no files, no Git, no settings of the Hub.
- The terminal keeps the size it has; it is not resized to the screen. No mouse, no paste, no
  copying text out.
- One Hub at a time.

## Building it (developers)

A debug build is the package `com.optermix.app.debug` ("OpTermix debug"), the released app
`com.optermix.app`: both can be on one device, and the device tests install and remove only the
debug one. (Before 0.11.0 they shared a name, and a test run removed a paired app.)

`android/` is a Gradle project (Kotlin, Jetpack Compose). The terminal engine is libghostty-vt
(`vendor/ghostty`), built by Zig 0.16 for Android, once for 64-bit ARM (`arm64-v8a`) and once for
32-bit ARM (`armeabi-v7a`), and wrapped by `android/native/vt_jni.c`.

`android/native/vt_abi.zig` is part of that wrapper. The library has one function that takes a
structure by value (the formatter's options), and on 32-bit ARM Zig 0.16 and C compilers put
such a structure in different places: called from C, the library read every option four bytes
off (plain text came back as HTML, and the app crashed on the test phone). The call is therefore
made from Zig, built by the same compiler as the library, and C hands the options over by
address. After a change of the engine, of Zig or of the NDK, run the engine's self-test on a
device of **each** ABI (a fault of one build does not show on the other):

```
ANDROID_SERIAL=<device> android/native/selftest.sh     # prints "selftest ok"
```

```
export ANDROID_HOME=<Android SDK with platform 37.2, build-tools 36.1.0 and an NDK>
cd android
./gradlew assembleDebug testDebugUnitTest lintDebug
```

Device tests need a phone or tablet over adb and a test Hub (see `PairingFlowTest`):

```
./gradlew connectedDebugAndroidTest \
  -Pandroid.testInstrumentationRunnerArguments.hub=http://127.0.0.1:<port> \
  -Pandroid.testInstrumentationRunnerArguments.ownerPassword=<owner password> \
  -Pandroid.testInstrumentationRunnerArguments.workspace=<a folder the Hub may open>
```

### Building a release

`./gradlew assembleRelease` gives an unsigned APK (this is what CI builds). To sign it, name a
properties file that lives **outside the repository**:

```
# release-signing.properties
storeFile=/absolute/path/to/optermix-release.jks
storePassword=…
keyAlias=optermix
keyPassword=…
```

```
./gradlew assembleRelease -Poptermix.signing=/absolute/path/to/release-signing.properties
```

The project's own key is made and backed up with `scripts/m10-release-key.sh` (its certificate's
fingerprint is in docs/android/RESERVED-IDS.md).

Android only installs an update that is signed with the same key as the installed app. A lost
key means every user has to uninstall and pair again, so the key has one encrypted backup kept
by the owner (docs/MILESTONE-10-PLAN.md, decision 5).
