# Milestone 10 plan — OpTermix for Android

Target: **OpTermix 0.10.0**, a native Android app (phone and tablet) that is a client of the
person's self-hosted OpTermix Hub. It is also the base that M11 (OpTermix Wear) builds on.
Starting point: `main` at v0.9.1.

Status (2026-12-09): **IN PROGRESS (S0)**. All seven owner decisions are made
([Owner decisions](#owner-decisions)). Nothing for Android is built yet.

## Scope

In scope (0.10.0):

- **Hub:** a phone/tablet credential (the device kind `mobile`, which M08 reserved), its pairing,
  owner approval in the web app, scoped access to `/api/v2`, `/events` and `/attach`, and
  revocation;
- **Android app** (`android/` in this repository, `applicationId` `com.optermix.app`):
  - pairing with a Hub;
  - machines, workspaces, tabs and terminals, read-only first;
  - a terminal view with take-control typing;
  - agents and Needs You;
  - a two-pane tablet layout;
- **Builds:** CI builds the app, and a signed APK is attached to the GitHub release (sideload).

Out of scope (later milestones or blocked):

- **Play Store upload.** The ids become permanent there, so it needs the domains, trademark
  searches and a Play developer account first ([android/RESERVED-IDS.md](android/RESERVED-IDS.md)).
- **Push notifications** (FCM or UnifiedPush). They are deferred by ADR-20 and planned
  content-free with M11.
- **Direct SSH from the phone**, as in the older design in
  [android/FUTURE-ANDROID-ARCHITECTURE.md](android/FUTURE-ANDROID-ARCHITECTURE.md). The phone
  reaches machines only through the Hub.
- **Files/Git editing on the phone.** Browsing may come in A3 if time allows.
- **Wear OS** (M11) and **iOS** (M12).

## Owner decisions

| # | Decision | Answer | Date |
|---|---|---|---|
| 1 | App type | Native Kotlin + Jetpack Compose (Material 3), not a wrapped PWA | 2026-12-09 |
| 2 | Test devices | The owner's Samsung phone and Samsung tablet over adb wireless debugging. No emulator (no VMs on this host) | 2026-12-09 |
| 3 | SDK location | an `android-sdk` folder on the host's /DATA SSD, outside the repo (not the shared root disk); Docker build cache pruned first (#56) | 2026-12-09 |
| 4 | Minimum Android | **Android 13 (API 33)** (the key type is now decision 7) | 2026-12-09 |
| 5 | Release signing key | Generated on this host, kept outside the repo, with an encrypted backup the owner stores; the same key later becomes the Play upload key (phone and watch share it) | 2026-12-09 |
| 6 | Terminal engine | **libghostty-vt through JNI**, the parser the desktop uses (`vendor/ghostty`, built by Zig 0.16 for `aarch64-linux-android` with the NDK; ghostty's build already has an `android_ndk` path) | 2026-12-09 |
| 7 | Mobile key type | **ECDSA P-256 in Android Keystore for every phone and tablet** (hardware-backed on every device; the owner's Tab A8 has Keymaster 4.0, which has no Ed25519). The Hub and `rea-protocol` accept P-256 only for `kind: mobile`; desktops stay Ed25519 | 2026-12-09 |

## Design summary

### Mobile credential (new ADR-21)

ADR-13 keeps two rules: no bearer tokens on `/api/v2` (they would cross Cloudflare's TLS
termination), and native clients do not reuse the browser cookie. The phone therefore works like
a desktop device:

1. **Pairing** reuses the M08 flow (`/api/v2/pairing/*`):
   - The owner opens a pairing window in the web app and reads out the 10-character code.
   - The phone sends a `PairRequest` with `kind: mobile`, `key_store: android-keystore` and a P-256
     public key (`alg: p256`). It has
     no `core` or `connector_version`, so these become optional only for `mobile`.
   - The owner compares fingerprints and approves (step-up). Approval creates the device, not a
     machine.
   - The phone pins the Hub key.
2. **Requests** carry a per-request ECDSA P-256 signature instead of a cookie:
   - Proposed canonical string:
     `rea-mobile-req.v1\nhub_id\ndevice_id\nMETHOD\npath?query\nsha256(body)\nts\nnonce`, with
     ±120 s and single-use nonces, as in pairing.
   - It travels in one header (`Authorization: Rea-Device …`). That header is refused on every
     cookie route today, so the two paths never mix.
   - The two WebSockets (`/events`, `/attach`) sign the upgrade request the same way.
   - No token is ever issued, so nothing reusable crosses the proxy.
3. **Scopes:** a mobile device gets `["mobile"]` (not `connector`). Routes that need a step-up for
   the owner need a fresh password step-up from the phone too. The existing
   `x-rea-client-class: phone` rule (ending terminals needs a step-up) applies.
4. **Revocation and rotation:** owner revoke, self-revoke on "Forget this Hub", and key rotation
   as for desktops. A revoked phone's sockets close with 4403.

### Android app

| Layer | Choice |
|---|---|
| UI | Kotlin, Jetpack Compose, Material 3; OpTermix colours `#44E5AE` / `#0B111A`; phone and tablet (window size classes) |
| Hub client | OkHttp (HTTP + WebSocket) with the signing interceptor; kotlinx.serialization models that mirror `rea-protocol` JSON |
| Keys | Android Keystore, non-exportable ECDSA P-256 key (decision 7); biometric/device-credential unlock before step-up actions |
| Hub trust | Hub URL plus the pinned `hub_pubkey` from pairing; a changed Hub key is refused, never accepted silently |
| Terminal | libghostty-vt (JNI, arm64 and x86_64 `.so`) parses the stream; Compose draws the cell grid. `rea-terminal.v2`: observe by default; typing only after "Take control" (lease); an extra-keys row (Esc, Ctrl, Tab, arrows) |
| Background | none: no service and nothing kept alive. Reconnect on resume using `rea-sync.v1` resume cursors |
| Storage | Hub URL, device id, pinned key, preferences in app-private storage; no secrets in plain files |

Security rules carried over: deep links (`optermix://`) never add a Hub, key or command; no
telemetry; terminal input is never queued or replayed offline.

## Slices

| Slice | Work | Needs |
|---|---|---|
| S0 | Baseline: SDK, NDK and Gradle on /DATA; spike: libghostty-vt built by Zig for `aarch64-linux-android` and called from a JNI shim; Android project skeleton; CI job (build + unit tests + lint); adb wireless pairing with the owner's phone | owner's phone for the adb pairing |
| S1 | ADR-21 mobile credential, threat-model update, contract amendments | — |
| S2 | `rea-protocol`: `mobile` PairRequest variant, `android-keystore` key store, `rea-mobile-req.v1` canonical string and verifier, with tests | — |
| S3 | Hub: mobile pairing (no machine), signed-request auth on `/api/v2`, `/events`, `/attach`, scopes, rate limits, revocation; owner toggle; `gateway/tests/m10-mobile.mjs` end to end | — |
| S4 | Web app: approve a phone (fingerprint, step-up), devices list shows phones and tablets, revoke | — |
| S5 | App: pairing screen (Hub URL, code, fingerprint check), Keystore key, pinned Hub key, Forget Hub | phone |
| S6 | App: Hub client (signed OkHttp, events socket with resume, models) and unit tests against a sandbox Hub | — |
| S7 | App A1: machines, workspaces, tabs, terminal list; read-only terminal view (observe) | phone |
| S8 | App A2: take control, keyboard and extra keys, resize/fit, release; reconnect after the app is backgrounded | phone |
| S9 | App: agents and Needs You (Approve/Deny only when the agent lists them; today release builds have no verified adapters, ADR-18) | phone |
| S10 | Tablet two-pane layout; landscape; hardware keyboard | tablet |
| S11 | Security pass (Hub and app), performance (battery, data use on an idle Hub connection), accessibility basics | phone |
| S12 | Release: 0.10.0 version bump, signed APK on the GitHub release, Hub image 0.10.0, docs (install from APK, pairing a phone), live Hub upgrade with OK | owner OK |

## Gates (0.10.0)

1. CI builds the Android app (debug and release), runs unit tests and lint: green.
2. A phone pairs with a sandbox Hub only after the owner approves it in the web app with matching fingerprints.
3. A wrong code, a reused nonce, a stale `ts`, a bad signature, or a request with no signature is refused (end-to-end test).
4. Phone requests carry no cookie and no bearer, and get no token; cookie routes still refuse device credentials (M08 security test passes unchanged).
5. A revoked phone loses API access and its sockets close (4403) within seconds.
6. A changed Hub key is refused by the app with a clear message.
7. The phone lists machines, workspaces and terminals that match the web app.
8. The terminal view shows live output (observe) on a real phone.
9. Typing works only after Take control; the desktop and web see the lease change; Release gives it back.
10. After the app is backgrounded and resumed, terminals and events resume without a full reload.
11. Step-up routes from the phone need a fresh password (and device unlock).
12. Needs You items appear; Approve/Deny are shown only when the agent lists them.
13. The tablet shows the two-pane layout in landscape.
14. No background service; idle data use is measured and recorded.
15. Upgrading the Hub from 0.9.x keeps pairing, devices and the hub id (drill).
16. The signed APK installs on the owner's phone and tablet, and v0.10.0 is published.

## Risks

- **Android 13 minimum (decision 4).** Older phones are excluded (a P-256 variant would be needed).
- **The device key lives only in the phone's Keystore.** A lost phone is handled by revoking it
  in the web app; re-pairing a new phone is the recovery path.
- **Terminal engine (decision 6).** The JNI build adds the NDK and a Zig cross-build to the app
  build and to CI, and the native library must be kept in step with the desktop's `vendor/ghostty`.
  The S0 spike proves it before any UI work depends on it.
- **Device-only testing.** UI tests run only while the owner's phone is connected. CI covers
  builds and unit tests.
- **Two key types in the Hub.** Desktops sign with Ed25519 and phones with P-256 (decision 7).
  The verifier picks the algorithm from the device's stored kind, never from the request.
- **Disk.** `/DATA/Storage/Developer-FastSSD` is an NTFS (fuseblk) volume: Zig's build cache
  fails there (rename with `RENAME_NOREPLACE` returns EINVAL). The SDK and NDK (read-only) live on
  /DATA; build caches (Zig, Gradle) and the Android project build stay on the ext4 root disk.

## S0 spike result (2026-12-09)

- SDK: cmdline-tools, platform 37.2 (AndroidX now needs compileSdk 37.1+), build-tools 36.1.0,
  NDK r30 (30.0.16248370, stable) in the `android-sdk` folder on the /DATA SSD (2.8 GB).
- `vendor/ghostty` builds libghostty-vt for `aarch64-linux-android.33` unchanged with Zig 0.16
  (`ANDROID_HOME` set; ghostty's `android_ndk` path and 16 KB pages): 205 exported
  `ghostty_*` functions, needs only `libc`/`libm`.
- A 40-line C JNI shim, linked with the static library by the NDK's clang, gives a 1.8 MB
  `libopt-vt.so` (arm64, stripped, 16 KB pages) that exports
  `Java_com_optermix_vt_Native_plainText`.
- The same shim on the host (x86_64) feeds SGR colours, CR/LF and a cursor move into a 40×5
  terminal and returns the expected screen text.
- adb wireless pairing with the owner's Galaxy Tab A8 (SM-X205, Android 14, One UI 6.1, arm64,
  Unisoc) works from this host (adb 37.0.3).
- The same code built as an Android executable runs **on the tablet** and prints the expected
  screen: libghostty-vt works on the device's CPU.
- **The tablet has no KeyMint.** It reports Keymaster 4.0
  (`android.hardware.hardware_keystore=4`, `android.hardware.keymaster@4.0-service`, first API
  level 30). Keymaster 4 has no Ed25519, so decision 4's hardware-backed Ed25519 key is **not
  possible on this tablet**. Hardware-backed ECDSA P-256 works on every Android Keystore. See
  decision 7.
- **App skeleton** (`android/`, Gradle 9.9.3 wrapper, AGP 9.5.3, Kotlin 2.5.0 Compose plugin,
  Compose BOM 2026.12.00, compileSdk 37.2, minSdk 33, arm64 only). `native/build-vt.sh` builds
  libghostty-vt and the JNI shim before every build. `assembleDebug`, `testDebugUnitTest` (1 test)
  and `lintDebug` (0 errors, 2 warnings: no x86_64 ABI for ChromeOS, `allowBackup`) pass.
- **On the tablet** (debug APK, 2026-12-09 05:13): the app loads `libopt-vt.so` through JNI and
  shows the parsed screen; an ECDSA **P-256 key is generated in the TEE** (`level=tee`) and
  signs and verifies; an Ed25519 Keystore key can be generated but **cannot sign**
  (`NoSuchAlgorithmException`). This confirms decision 7.
- CI: a new `android` job in `ci.yml` (bucket `android/`, `vendor/ghostty/`) installs platform
  37.2 and NDK r30 on the runner's SDK and runs the same three tasks.
