# OpTermix for Android (0.10.0)

The app shows the machines and terminals of **your own OpTermix Hub** on a phone or tablet, lets
you watch a terminal live, take control and type, and tells you when a coding agent waits for
you. It talks to your Hub and to nothing else: there is no account and no service in between.

Status: built and tested on a Samsung Galaxy Tab A8 (Android 14). Not yet tested on a phone.

## What you need

- Android 13 or later, a 64-bit ARM device (every phone and tablet of the last years).
- OpTermix Hub 0.10.0 or later, reachable from the device over **https**.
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

1. In the Hub's web app open **Pair a device** and open a pairing window. It shows a code.
2. In the app type the Hub's address (`https://…`), the code, and a name for the device.
3. Both screens now show a **fingerprint** (a 4×4 grid of characters). Compare them.
4. In the web app tick "The phone shows the same fingerprint" and press **Approve device**.

The device makes a key that stays inside its secure hardware. No password or token is stored on
it. The Hub's own key is remembered at pairing: if the address later answers as another Hub, the
app refuses it and sends it nothing.

## Use it

- **The list** shows your machines and their terminals, live. On a tablet held sideways the list
  stays on the left and the open terminal is on the right.
- **A terminal** opens for watching. **Take control** lets this device type; the header says who
  controls it otherwise. **Release** gives control back, and so does leaving the terminal or the
  app.
- **Typing.** `Line`: type a line and press Send (it adds Enter). `Direct`: every key goes to the
  terminal as you press it, which is what full-screen programs (vim, htop) need; it is the
  default when a keyboard is attached. The keys row has Esc, Tab, Ctrl, arrows, Home, End and
  the like. Nothing you type is kept to be sent later: without a connection it is not sent.
- **Needs you.** When an agent wants permission, has a question, needs a sign-in, stopped with an
  error or finished, a card appears above the list with the agent's own words. Tap it to open
  its terminal; answer there after taking control. "Mark seen" clears a finished one.

## Notifications

In the app: **Hub › Notify me when an agent needs me**. Android asks for the notification
permission. While this is on, the app keeps one connection to your Hub open in the background,
and Android shows that it runs.

- A notification says which agent waits and for what. On a locked screen it says only
  "An agent needs you".
- It has no buttons. Tapping it opens that terminal.
- Android may delay notifications while the device sleeps. **Battery settings** in the same panel
  opens the system screen where you can let OpTermix run unrestricted.
- The connection uses little data (about 0.4 MB a day of content; measured on the test tablet).

## If the device is lost, or you stop using it

- Lost: in the web app, **Settings › My devices › Revoke**. It is cut off at once.
- Not needed any more: in the app, **Hub › Forget this Hub**. The device tells the Hub to remove
  it and deletes its key.
- A paired device that is not used for 90 days lapses by itself.

## What it does not do (0.10.0)

- No Approve/Deny buttons: you answer an agent in its terminal.
- No changes to the workspace (new tabs, splits), no files, no Git, no settings of the Hub.
- The terminal keeps the size it has; it is not resized to the screen. No mouse, no paste, no
  copying text out.
- One Hub at a time.

## Building it (developers)

`android/` is a Gradle project (Kotlin, Jetpack Compose). The terminal engine is libghostty-vt
(`vendor/ghostty`), built by Zig 0.16 for Android and wrapped by `android/native/vt_jni.c`.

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
