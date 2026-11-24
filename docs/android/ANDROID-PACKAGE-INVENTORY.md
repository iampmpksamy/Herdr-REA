# Android package inventory (observed)

Source: `android_package_show` `ev_a1651469…`, `android_classes_find` `ev_7cecdaa3…` / `ev_ad559b3a…`.
Names only; no code was copied.

## Components (13; 2 reachable from other apps)

| Kind | Name | Exported | Notes |
|---|---|---|---|
| activity | `dev.herdr.mobile.MainActivity` | **yes** | launcher; deep links `herdrmobile://` and `exp+herdr-mobile://` (Expo dev scheme) |
| receiver | `androidx.profileinstaller.ProfileInstallReceiver` | **yes** | standard AndroidX baseline-profile receiver |
| activity | `com.pairip.licensecheck.LicenseActivity` | no | PairIP license check |
| activity | `com.canhub.cropper.CropImageActivity`, `expo.modules.imagepicker.ExpoCropImageActivity` | no | image picking / cropping (attachments) |
| provider | `RNCWebViewFileProvider`, `FileSystemFileProvider`, `ClipboardFileProvider`, `ImagePickerFileProvider`, `CropFileProvider`, `InitializationProvider` | no | file sharing inside the app |
| service | `androidx.room.MultiInstanceInvalidationService` | no | Room database (local storage) |
| service | `com.google.android.gms.metadata.ModuleDependencies` | no | Play services metadata |

## App's own code (package `dev.herdr`, 79 classes)

| Area | Classes | Inferred role (from names only) |
|---|---|---|
| App shell | `MainActivity`, `MainApplication`, `BuildConfig`, `R$*` | React Native host |
| SSH module | `ExpoHerdrSshModule` (+ ~60 coroutine/lambda classes) | Expo native module exposing SSH to JavaScript |
| | `SshConnectionConfig`, `SshEndpoint`, `ActiveConnection` | connection settings and live sessions |
| | `PinningVerifier` | host-key pinning (verifier for the SSH library) |
| | `MinisignVerifier` | verifying signed downloads (minisign signatures) |
| | `installUnixBridge`, `installWindowsBridge` | installing a helper/core on the remote machine |
| | `collectProbeOutput`, `commandOutput`, `execOrEmpty`, `checksum` | probing the machine, running commands, checking downloads |

## Third-party libraries seen (class prefixes)

React Native / Expo (`expo.modules.*`, `com.facebook.react`), react-native-webview,
CanHub image cropper, AndroidX (Room, startup, profile installer), Google Play services,
PairIP, and an SSH stack (511 classes matching "ssh", including sshj with SFTP support).
