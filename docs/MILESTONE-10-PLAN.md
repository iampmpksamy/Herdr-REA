# Milestone 10 plan — OpTermix for Android

Target: **OpTermix 0.10.0**, a native Android app (phone and tablet) that is a client of the
person's self-hosted OpTermix Hub. It is also the base that M11 (OpTermix Wear) builds on.
Starting point: `main` at v0.9.1.

Status (2026-12-09): **IN PROGRESS** (S0–S11 done; S12: the release is prepared and drilled; publishing and the live Hub upgrade wait for the owner's OK). All seven owner decisions are made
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
| 4 | Minimum Android | **Android 10 (API 29)**, on 64-bit and 32-bit ARM, from 0.12.0 (the owner, 2026-12-10: their phone is a Galaxy J8 with Android 10 on a 32-bit system). 0.10.0 and 0.11.0: Android 13 (API 33), 64-bit only. (The key type is decision 7) | 2026-12-09, changed 2026-12-10 |
| 5 | Release signing key | Generated on this host, kept outside the repo, with an encrypted backup the owner stores; the same key later becomes the Play upload key (phone and watch share it) | 2026-12-09 |
| 6 | Terminal engine | **libghostty-vt through JNI**, the parser the desktop uses (`vendor/ghostty`, built by Zig 0.16 for `aarch64-linux-android` with the NDK; ghostty's build already has an `android_ndk` path); from 0.12.0 also for `arm-linux-androideabi` (32-bit ARM), with the one by-value call made from Zig (`android/native/vt_abi.zig`) | 2026-12-09 |
| 7 | Mobile key type | **ECDSA P-256 in Android Keystore for every phone and tablet** (hardware-backed on every device; the owner's Tab A8 has Keymaster 4.0, which has no Ed25519). The Hub and `rea-protocol` accept P-256 only for `kind: mobile`; desktops stay Ed25519 | 2026-12-09 |
| 8 | Notifications | The owner asked for them. Built without any outside service: the app keeps one listening connection to the Hub open (a foreground service), opt-in. A push service (FCM, UnifiedPush) needs an account or a service outside the Hub: the owner does not want one now and will look at it later | 2026-12-09 |

## Design summary

### Mobile credential (ADR-21, built in S1–S3)

ADR-13 keeps two rules: no bearer tokens on `/api/v2` (they would cross Cloudflare's TLS
termination), and native clients do not reuse the browser cookie. A phone is therefore a *mobile
device* with its own key and no session at all
([ARCHITECTURE-DECISIONS.md](ARCHITECTURE-DECISIONS.md) ADR-21,
[DEVICE-PAIRING.md](DEVICE-PAIRING.md) section 11):

1. **Pairing** uses the owner's pairing window, the typed code and the fingerprint match:
   - The phone sends a `MobilePairRequest` (P-256 public key, form, model, Android version, key
     store) to `POST /api/v2/mobile/pairing/requests`.
   - The owner compares fingerprints and approves in the web app (step-up). Approval creates a
     row in `mobile_devices` (schema 3) and no machine.
   - The phone polls, gets an answer signed by the Hub's Ed25519 key, and pins that key.
2. **Requests** carry a signature and nothing else:
   - `Authorization: Rea-Mobile v=1,device=…,ts=…,nonce=…,sig=…`, signed over
     `rea-mobile-req.v1`, hub_id, device_id, METHOD, path and query, hex(SHA-256(body)), ts, nonce.
   - `ts` within 120 s; a nonce is accepted once and stored until it lapses.
   - The two WebSocket upgrades (`/events`, `/attach`) are signed the same way.
   - No cookie, bearer or token is ever issued, so nothing reusable crosses the proxy.
3. **Deny by default.** One middleware admits a signed request only to the routes on its list
   (`mobile::ALLOWED`): machines, workspaces, terminals, agents, the inbox and preferences
   (read), the two sockets, and the device's own `hello` and `reauth`. Every other route answers
   `403 mobile_not_allowed`. Later slices open a route by adding one line, as a reviewed decision.
4. **Step-up** is per device: `POST /api/v2/mobile/reauth` with the owner's password, 10 minutes.
5. **Lifetime and revocation.** 90 days from the last use, no rotation (the key cannot leave the
   phone). The owner revokes a device in the web app; "Forget this Hub" is a signed self-revoke.
   A revoked device's next request is `403 revoked`; its sockets are woken and close at once
   (4401), and nothing they receive after the revocation is acted on.
6. **Switches.** `REA_HUB_MOBILE=1` and an owner toggle (default off).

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
5. A revoked phone loses API access at once, its sockets close (4401) within 2 s, and nothing it sends afterwards is acted on.
6. A changed Hub key is refused by the app with a clear message.
7. The phone lists machines, workspaces and terminals that match the web app.
8. The terminal view shows live output (observe) on a real phone.
9. Typing works only after Take control; the desktop and web see the lease change; Release gives it back.
10. After the app is backgrounded and resumed, terminals and events resume without a full reload.
11. Step-up routes from the phone need a fresh password (and device unlock).
12. Needs You items appear; Approve/Deny are shown only when the agent lists them.
13. The tablet shows the two-pane layout in landscape.
14. No background service unless the person turned notifications on (decision 8); idle data use is measured and recorded.
15. Upgrading the Hub from 0.9.x keeps pairing, devices and the hub id (drill).
16. The signed APK installs on the owner's phone and tablet, and v0.10.0 is published.

## Risks

- **Android 10 minimum (decision 4, changed 2026-12-10; it was Android 13).** Android 10 is run
  on one phone (Galaxy J8) and Android 14 on one tablet; Android 11, 12 and 13 use the same code
  paths as one of the two but were run on no device.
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

## S1–S3 result (2026-12-09): the Hub knows phones

All newly executed on `feature/m10-android`.

- **S1** ADR-21; threat rows 32–38 and tests TM-32…TM-38 in
  [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md); [DEVICE-PAIRING.md](DEVICE-PAIRING.md) section 11.
- **S2** `rea-protocol` feature `mobile` (RustCrypto `p256` 0.14): the signed strings, strict
  P-256 verification, the pairing bodies, the `Rea-Mobile` credential. 121 tests with all
  features (9 new, with the RFC 6979 vector).
- **S3** Hub: schema 3 (additive), `gateway/src/mobile.rs`, the guards, the sockets, the owner's
  toggle and device list. `cargo test`: 219 pass (9 new mobile tests, one of which calls every
  declared route with a valid signature); clippy clean. Evidence:
  [evidence/m10/s3/](evidence/m10/s3/).

| Run | Result | Serves |
|---|---|---|
| `gateway/tests/m10-mobile.mjs` (sandbox Hub and core, real sockets, a Node P-256 "phone") | 27 pass, 0 fail | gates 2, 3, 4, 5, 6, 7, 8, 9, 11 (Hub side) |
| `gateway/tests/m10-migrate.mjs` (the real 0.9.0 binary → the new Hub → back) | 8 pass, 0 fail | gate 15 (Hub side; the container drill comes with S12) |
| `gateway/tests/m08-migrate.mjs` (0.7.0 → schema 3 → back) | 14 pass, 0 fail | regression |
| `gateway/tests/m08-pairing.mjs`, `m08-sync.mjs`, `m08-connector.mjs` (the real connector) | 72, 47 and 54 pass, 0 fail | regression (desktop pairing, sockets, relayed terminals) |

Measured: a phone holding control of a terminal was revoked; both its sockets closed 32 ms later,
and what it typed after the revocation never reached the terminal.

**Independent review.** A second reader went through S3 looking for ways in. It found no way past
the signature or the route list, and four weaknesses, all fixed and tested before this was pushed:

| Finding | Fix |
|---|---|
| Knowing a device id (or replaying one request) could use up that phone's request budget | the budget is spent only by a new request the device's own key signed |
| A flood of bad signatures wrote an audit row each | audited at most 30 per address and 300 overall in ten minutes |
| The event stream gave a phone the device list and pairing state the route list withholds | a phone's stream carries neither; its snapshot names only itself |
| A revoked phone's socket closed at a 30 s timer, which a stalled socket could delay | sockets are woken by the revocation, and every message is checked against it |

Stated in ADR-21 as by design: a paired phone can type into any terminal after taking control
(like the web app), so pairing a phone is as serious as signing a browser in; and the TLS
terminator could alter display-only fields (AR-1).

Not done yet, by plan: the web app's screens for phones (S4: the API is there and the existing
approve dialog already works for a phone's request), the Android app beyond the S0 check screen
(S5 on), opening change routes to phones (workspace edits, starting terminals, Needs You answers:
S8/S9, one reviewed line each), the container upgrade drill and `REA_HUB_MOBILE` in the CasaOS
file (S12).

## S4 result (2026-12-09): the web app's screens for phones

Newly executed on `feature/m10-android`.

- **Settings › Server connection:** an "Allow phones and tablets" switch (step-up), with what a
  paired phone can do and whether `REA_HUB_MOBILE` lets it be turned on.
- **Pair a device:** one page for desktops and phones. A phone's request shows what it is
  (`Android 14 phone · <model>`), where its key lives, its fingerprint grid, and a warning that a
  paired phone can watch terminals and type after taking control. Approve stays off until the
  fingerprint is confirmed.
- **My devices:** phones and tablets beside desktops (type, key storage, "In use" / "Not open",
  "lapses after 90 days without use"), with rename and revoke; the revoke dialog says what
  happens to a phone.
- **Security:** a "Phones and tablets" card (no password or token on the phone; what it can and
  cannot do; where to revoke a lost one).

| Run | Result |
|---|---|
| `ng test` | 136 pass (4 new: device type, word, icon, key store, hostile model text) |
| `web/e2e/m10-phone.spec.ts`, Chrome, sandbox Hub: toggle, window, a Node P-256 phone's request, fingerprint, approve, its signed requests, My devices, revoke (403 at once), toggle off | 1 pass |
| Regression in the same run: `m08-pair` (a real connector pairs a desktop), `m08-mobile`, `m08-security`, `m09-brand` | 9 pass |

`m10-phone` needs no connector and no sandbox device, so CI runs it on Chrome, Firefox and WebKit
(the web job's Hub now starts with `REA_HUB_MOBILE=1`). Screenshots:
[evidence/m10/s4/shots/](evidence/m10/s4/shots/).

Gate 2's web half is done: a phone pairs only after the owner approves it in the web app with
matching fingerprints. The gate itself is counted when the Android app does it (S5).

## S5 result (2026-12-09): the app pairs, on the owner's tablet

Newly executed on `feature/m10-android`, on the owner's Galaxy Tab A8 (SM-X205, Android 14) over
adb wireless debugging, against a sandbox Hub that listens on this host's loopback only
(`adb reverse`: nothing was opened on the LAN, no firewall or device setting was changed).

**The app** (`android/app`, debug build; release builds refuse `http://`):

- **Connect to your Hub:** the Hub's address, the owner's pairing code, this device's name.
- **Approve on <Hub>:** the fingerprint as the same 4×4 grid the web app shows, while it polls.
- **Paired with <Hub>:** "Connected. The Hub proved its key." after `hello`; the Hub's address
  and key fingerprint; Check connection; Forget this Hub.
- The key is ECDSA P-256 made in Android Keystore (`android-tee` on this tablet). The app refuses
  to pair with a software-only key, and signs once as a self-check before it sends anything.
- The Hub's Ed25519 signatures (the approval, `hello`) are verified with Tink: Android has no
  Ed25519 before version 15. An answer the pinned key did not sign is never believed.
- No password, cookie or token is stored: only the Hub's address, id, public key and name, and
  this device's id and name, in app-private storage.

| Run | Result | Serves |
|---|---|---|
| `testDebugUnitTest` (JVM): the signed strings equal the Hub's, DER → `r‖s`, the RFC 8032 vector through Tink, poll and `hello` answers believed only when the pinned Hub signed them, addresses, codes, messages | 7 pass | gates 3, 6 |
| `connectedDebugAndroidTest` on the tablet: pairs only after the owner approves the request with the fingerprint this screen shows (kind, model, Android version, hardware key store as the owner sees them); `hello` verified; a Hub key other than the pinned one is refused; a revoked device is told so; Forget removes the key | 1 pass | gates 2, 6 (device) |
| same run: a wrong code pairs nothing and keeps no key; a denied request ends the wait | 1 pass | gate 3 (device) |
| `lintDebug` | 0 errors, 2 warnings (no x86_64 ABI for ChromeOS; `allowBackup`) | gate 1 |

Screenshots from the tablet (the app's own window): [evidence/m10/s5/shots/](evidence/m10/s5/shots/).

**Found on the device.** A key generated with "unlocked device required" is created on this tablet
but then refuses to sign ("User not authenticated", Keymaster 4.0). The flag is not used; the key
is still non-exportable and hardware-backed. Asking for the device unlock before the app opens is
S11's (with a signing self-test per device), not a key property.

**CI** builds the app and its device tests, runs the JVM tests and lint. The device tests
themselves need the owner's phone or tablet:

```
scripts/m08-sandbox.sh hub-start an 18960        # REA_HUB_MOBILE=1; owner set up once
adb reverse tcp:18960 tcp:18960
cd android && ./gradlew connectedDebugAndroidTest \
  -Pandroid.testInstrumentationRunnerArguments.hub=http://127.0.0.1:18960 \
  -Pandroid.testInstrumentationRunnerArguments.ownerPassword=<sandbox owner password>
```

Gates 2 and 6 now pass on a real device against a sandbox Hub. They are counted at release, with
the signed APK and the live Hub (S12).

## S6–S7 result (2026-12-09): machines and a live terminal on the tablet

Newly executed on `feature/m10-android`, on the owner's Galaxy Tab A8 against a sandbox Hub on
host loopback (`adb reverse`), as in S5.

- **S6 Hub client.** `rea-sync.v1` over a signed upgrade: a snapshot, then events, kept in a small
  model of machines and terminals; a reconnect resumes from its cursor (1 s to 30 s backoff). The
  streams are open only between `onStart` and `onStop`: nothing runs in the background. A stream
  the Hub ends (4401, or a refused upgrade) stops instead of retrying.
- **S7 screens.** Home: the Hub's machines with their terminals, live, and who controls each.
  Terminal: `rea-terminal.v2` in observe mode over a signed upgrade; the bytes go through
  libghostty-vt (JNI: a terminal object with create, write, resize, text) and the screen is
  shown as monospace text, scrolling both ways. Nothing typed on the device is sent.
- Text from the Hub (names, titles, folders, holder labels) is cleaned of control and
  text-direction characters and capped before it is shown.

| Run | Result | Serves |
|---|---|---|
| `testDebugUnitTest` (JVM): 7 from S5, plus the sync model against the contract's own fixtures (`protocol/rea-protocol/fixtures/sync`), hostile entries cleaned or dropped | 9 pass | gate 7 |
| `connectedDebugAndroidTest` on the tablet: after pairing, Home shows the Hub's machine live; a terminal the owner starts appears without a refresh; the owner types in a browser-like socket and the output (`TAB-42-seen`, then more) appears on the tablet | 1 pass (with the S5 flow) | gates 7, 8 (device) |
| same run: wrong code, denial | 1 pass | gate 3 |
| `lintDebug` | 0 errors, 2 warnings | gate 1 |

Screenshots from the tablet: [evidence/m10/s7/shots/](evidence/m10/s7/shots/).

**Not yet (S8 on).** Colours and text styles in the terminal view (the screen is plain text now);
fitting the font to the terminal's width; typing (Take control, the keyboard, extra keys);
the workspace layout (spaces, tabs); Needs You; the two-pane tablet layout.

## S8 result (2026-12-09): colours, Take control and typing on the tablet

Newly executed on `feature/m10-s8`, on the owner's Galaxy Tab A8 against a sandbox Hub on host
loopback, as before.

- **Colours and styles.** libghostty-vt writes the screen with SGR sequences only; `core/Sgr.kt`
  reads them into styled spans (16, 256 and true colours, bold, dim, italic, underline, inverse,
  strike). Any other escape sequence in that text is dropped, never shown or acted on. The cursor
  is drawn where the engine says it is. The text is sized so the terminal's columns fit the width
  (7 to 15 sp), and scrolls both ways when they cannot.
- **Take control / Release.** The terminal opens watching. "Take control" asks the Hub for the
  lease on the open stream; the Hub's `control` answer decides, and the header says who holds it
  otherwise ("Watching · Browser controls it").
- **Typing.** Only while this device holds the lease: a line field (Send adds Enter) and a keys
  row (Esc, Tab, Ctrl, ^C, ^D, arrows, Backspace, Enter). Input is never queued: without an open
  stream in control mode nothing is sent, now or later.

| Run | Result | Serves |
|---|---|---|
| `testDebugUnitTest` (JVM): 9 from before, plus the SGR reader on the formatter's real output, hostile escapes dropped, key bytes | 12 pass | gates 8, 9 |
| `connectedDebugAndroidTest` on the tablet: watching shows "Browser controls it" and no input field; after Take control a typed `printf` runs (green text on the tablet) and the Hub's lease names this device; `sleep 300` then ^C from the keys row, then another command; Release: watching again, no holder on the Hub | 1 pass (with the S5–S7 flow) | gates 8, 9 (device) |
| same run: wrong code, denial | 1 pass | gate 3 |
| `lintDebug` | 0 errors, 2 warnings | gate 1 |

Screenshot from the tablet: [evidence/m10/s8/shots/](evidence/m10/s8/shots/).

**Limits, stated.** Typing is by line plus single keys, not key by key: full-screen programs (vim,
htop) can be watched and steered with the keys row but not typed into comfortably. A hardware
keyboard is not read key by key either (S10). The terminal keeps its size when this device takes
control (`fit=keep`); resizing it to the phone's screen is not built. A wide character before the
cursor shifts the drawn cursor by a cell.

## S9 result (2026-12-09): Needs You on the tablet

Newly executed on `feature/m10-s9`, on the owner's Galaxy Tab A8 against a sandbox Hub on host
loopback.

- **The list.** The app subscribes to the `inbox` topic: the Hub's Needs You items (an agent that
  wants permission, has a question, needs a sign-in, stopped with an error, or finished) show as
  a card above the machines, newest first, live. A card opens its terminal.
- **Mark seen.** One route was opened to phones, reviewed: `POST /api/v2/inbox/{id}/seen`. It
  raises a terminal's seen mark to its turn (never lowers it, types nothing). Offered only where
  the Hub lists it (a finished turn).
- **Answers stay closed.** There are no Approve/Deny buttons in the app, and
  `POST /inbox/{id}/answer` and the pin route are refused for a phone (`403 mobile_not_allowed`).
  A phone answers an agent by opening the terminal and taking control: the person sees the prompt
  they answer.

| Run | Result | Serves |
|---|---|---|
| `gateway/tests/m10-mobile.mjs` (sandbox Hub): the S3 checks, with answer and pin in the closed list, and Mark seen open (404 for an item that does not exist, not 403) | 28 pass | gates 4, 12 |
| `cargo test mobile` (gateway) | 9 pass | gate 4 |
| `testDebugUnitTest`: inbox from the snapshot and its events, headline text, a malformed item dropped | 12 pass | gate 12 |
| `connectedDebugAndroidTest` on the tablet: a fake agent reports over OSC 7501 (working, blocked for permission, done); the card "Claude Code wants permission" appears with no Mark seen and no answer button; then "Claude Code finished" with Mark seen, which takes the card away; then control again and ^C | 1 pass (with the S5–S8 flow) | gate 12 (device) |
| same run: wrong code, denial | 1 pass | gate 3 |

Evidence: [evidence/m10/s9/](evidence/m10/s9/).

**Limits, stated (both lifted in S9b below).** No notifications. The card showed the agent and
the kind without the prompt's text: the test's fake agent sent its `msg` as plain text, which the
core does not keep (the note written here first, that the core keeps no message, was wrong).

## S9b result (2026-12-09): the agent's words on the card, and notifications

Asked for by the owner after S9. Newly executed on `feature/m10-notify`, on the owner's Galaxy Tab
A8 against a sandbox Hub on host loopback.

**The prompt's text.** The cause was in the tests, not in the product: herdr-core keeps a report's
`msg` only as base64, and the fake agents sent it plain. Checked with the real core and the real
agents (docs/AGENT-INTEGRATION.md, "The agent's own words"): Claude Code reports
`msg:"trust this folder"`, Antigravity `msg:"Sign in required"`. The Hub already passed `msg` on.
Changed: the app knows the agents by the names they report (`claude-code`), the card shows the
words on their own line, and the web and app tests now send `msg` as the agents do and check the
words on screen.

**Notifications** (decision 8; ADR-21 amendment; TM-39): opt-in in the Hub panel; a foreground
service keeps one signed stream open, subscribed to `inbox` only; a notification carries the
agent's words, shows none of them on a locked screen, has no buttons, and opens its terminal.

| Run | Result | Serves |
|---|---|---|
| The real core (0.1.22) with eight report forms, and Claude Code, Codex and Antigravity at their first screen in a sandbox terminal (no model call) | base64 `msg` kept; plain dropped; table in AGENT-INTEGRATION | gate 12 |
| `web/e2e/m08-inbox.spec.ts` (chrome, sandbox Hub): the banner on Home and the card on Agents show "Run cargo test?" | 1 pass | gate 12 (web) |
| `testDebugUnitTest`: 12 from before, the notification texts, the once/replace/remove rules, `claude-code`, the inbox-only subscription | 15 pass | gate 12 |
| `connectedDebugAndroidTest` on the tablet: notifications off by default; on, the service says "Connected"; a prompt while the list is not on screen gives one notification "Claude Code wants permission" / "Run tests?" (private, public title "An agent needs you", no buttons); tapping it opens that terminal; the card shows the same words; with the app off screen a Tamil question from a second terminal is announced and shown on return; the finished turn removes the stale notification; revoked: the service ends and says why; Forget: none left | 1 pass (with the S5–S9 flow) | gates 5, 12 (device) |
| same run: wrong code, denial | 1 pass | gate 3 |
| `lintDebug` | 0 errors | gate 1 |

Evidence: [evidence/m10/s9/](evidence/m10/s9/) (`App-Needs-You.png`, `App-Needs-You-Tamil.png`,
`App-Notify-On.png`). No picture of the notification shade is kept: it would show the tablet's
other notifications.

**Limits, stated.**
- Not tested: a restart of the tablet (the service is started again by `BOOT_COMPLETED` and
  `MY_PACKAGE_REPLACED`; restarting the owner's tablet needs their word), and how long Android
  keeps the connection on a sleeping device. Android may delay a notification while the device
  sleeps deeply unless the app runs unrestricted on battery; a push service would not have this
  limit (decision 8).
- The open connection costs some battery; how much was not measured.
- Google Play reviews the `specialUse` foreground service type at submission (a risk for the
  store slice, not for the 0.10.0 APK).
- An agent that sends no `msg` gives a card and a notification with the terminal's title instead.
  Codex sent no report at all at its trust screen: nothing can be shown for it there.
- A report whose `msg` has a line break or another control character is dropped whole by the
  core (upstream behaviour, not changed here).

## S10 result (2026-12-09): two panes, direct typing, a hardware keyboard, rotation

Newly executed on `feature/m10-s10`, on the owner's Galaxy Tab A8 (900 × 1440 dp) against a sandbox
Hub on host loopback.

- **Two panes.** On a screen 840 dp wide or more that is wider than tall (a tablet in landscape)
  the list stays on the left and the open terminal is on the right; the open terminal's row is
  marked. Upright, and on a phone, the terminal has the whole screen as before.
- **Rotation** no longer restarts the app: the open stream goes on, and control is kept.
- **Direct typing.** A second way to type, next to "a line at a time": every key goes to the
  terminal as it is pressed (the default when a hardware keyboard is attached; the `Line`/`Direct`
  key switches). It works through a text field the keyboard talks to: each change of the field
  is sent as its difference (a DEL per character taken away, then the new ones), so a word the
  keyboard replaces is replaced in the terminal too. The field is a password field: the keyboard
  does not predict, correct or remember what is typed.
- **Keys.** Enter, Tab, Esc, Backspace, Delete, Insert, arrows, Home, End, Page Up/Down and F1 to
  F12 from a hardware keyboard, with Shift, Alt and Ctrl as xterm sends them; Ctrl and Alt with a
  character. Arrows, Home and End follow the program's cursor-key mode (DECCKM), read from
  libghostty-vt, so vim and less get the sequences they ask for. The keys row gained Home, End,
  PgUp and PgDn.
- **Leaving and returning (gate 10).** When the app leaves the screen its streams close and a
  lease this device held is given back at once (not after the Hub's 30 s grace; the same when a
  controlled terminal is closed). On return the terminal that was open is watched again by
  itself, its last screen still shown; it is never controlled again by itself.

| Run | Result | Serves |
|---|---|---|
| `testDebugUnitTest`: 15 from before; xterm key sequences, modifiers, application cursor keys, Ctrl/Alt characters; the direct-typing difference (typing, Backspace into the cushion, a corrected word, a replaced field never taking more than was typed) | 19 pass | gates 9, 13 |
| The native shim's self-check built for the host (`vt_jni.c` with `OPT_MAIN`, against the host libghostty-vt): the cursor-key mode reads reset, then set after `CSI ? 1 h` | `decckm 0 -> 1`, exit 0 (run by hand; not a CI job) | gate 9 |
| `connectedDebugAndroidTest` on the tablet, landscape: list and terminal side by side; Direct: typed text is echoed before Enter, two Backspaces and a correction, Enter runs it, Up and Enter run it again, Ctrl+C ends `sleep 300`, the keys row's Ctrl with `l` clears the screen; both rotations keep control (one pane upright, two in landscape); leaving the screen frees the lease on the Hub, the return watches again without control, and a line typed after taking control anew runs | 1 pass (with the S5–S9b flow) | gates 9, 10, 13 (device) |
| same run: wrong code, denial | 1 pass | gate 3 |
| `lintDebug` | 0 errors, 2 warnings | gate 1 |

Evidence: [evidence/m10/s10/shots/](evidence/m10/s10/shots/) (`App-Two-Pane.png`,
`App-Portrait.png`, `App-Terminal-Direct.png`).

**About the runs.** The final code passed twice in a row. Of the runs before it, one failed
because the owner touched the tablet during the test (a terminal opened under the finger), and
one timed out once at an older step (the output of the first typed line did not appear within
20 s); that step passed in every other run and its cause was not found. The step now reports
what the screen shows if it happens again.

**Limits, stated.**
- No physical keyboard was attached: hardware keys were sent as key events by the test, and the
  on-screen keyboard was driven through Android's text input, not by tapping the Samsung
  keyboard's keys. Both need a try by hand.
- The terminal keeps its size. A terminal of the Hub's own core that nobody controls is 200 × 120
  (the core's size for it), so its text is small on a tablet and scrolls sideways on a phone:
  "fit to this screen" is not built.
- No mouse or trackpad reporting, no paste, no selecting and copying text.
- A phone was not tested (the owner's phone was not connected): there the layout is the one-pane
  one this tablet shows upright.

## S11 result (2026-12-09): security pass, idle data use, accessibility basics

Newly executed on `feature/m10-s11`, on the owner's Galaxy Tab A8 against a sandbox Hub on host
loopback. The security pass is the author's own reading of the app and of the Hub's changes
since S3 (one route, `inbox/{id}/seen`); no second reviewer read it.

**Security: found and changed.**

| Found | Changed |
|---|---|
| The Hub proved its pinned key only on "Check connection" and at the app's start; the streams themselves compared public values (id and key) that an impostor can show | `HubClient.proves`: the Hub signs a fresh nonce with the pinned key before every events stream, before a terminal when the last proof is older than ten minutes, and before every connection of the notification service. A Hub showing another key gets no signed request (TM-37) |
| A device-to-device transfer (Android 12 and later) could copy the app's stored pairing to a device without its key | data extraction rules exclude everything, for cloud backup and for transfer (TM-40) |
| The recent-apps list showed a picture of the terminal | `setRecentsScreenshotEnabled(false)` (TM-40) |
| Every `HubClient` made its own HTTP client: a spare connection stayed open per request for five minutes (8 connections where 2 were in use) | one shared client, one spare connection for a minute |

**Security: looked at, left as it is.**
- The Keystore key is usable while the device is locked. It has to be: the notification service
  signs its connection with the screen off (decision 8), and the "unlocked device only" key
  could not sign at all on the Tab A8 (S5). What an unlocked device in the wrong hands could do
  is bounded by the route list (ADR-21), revocation, and the lock below if the owner wants it.
- Exported: only the launcher activity. The service and the start receiver are not exported; a
  terminal ref from an intent is checked against the ref format and only ever opens a terminal
  for watching.
- Nothing is written to the log; no secret is stored (the pairing data is ids and public keys).
- Release builds refuse plain http (manifest and `HubUrl.parse`); only debug builds allow it.

**Proposed, not built (the owner's call, and it needs the owner's hands to try):** an app lock,
"ask for fingerprint or screen lock when OpTermix opens". It cannot be tested by the device
tests: Android's unlock prompt takes the owner's own fingerprint or PIN.

**Gate 11** ("step-up routes from the phone need a fresh password and device unlock"): no step-up
route is open to phones in 0.10.0. The Hub's `POST /mobile/reauth` exists and is tested
(`m10-mobile.mjs`); the app has no screen for it because nothing it does needs it yet.

**Idle data use (gate 14),** measured: TCP payload bytes on the Hub's side of the app's
connections, sampled every 5 s while a device test held each state for 150 s
([evidence/m10/s11/idle-data.json](evidence/m10/s11/idle-data.json)).

| State | Open streams | Bytes per minute | Per hour |
|---|---|---|---|
| The list on screen, notifications on | 2 (the app's, the service's) | 525 | 31.5 kB |
| The app off screen: the notification service only | 1 | 263 | 15.8 kB |

One stream costs about 263 bytes a minute (0.38 MB a day): the Hub's heartbeat every 15 s and the
app's ping every 20 s. Not counted: TCP/IP headers and, over https, TLS records (the test Hub is
plain http on loopback); with them the wire carries roughly three times as much. **Battery was
not measured.** A message crosses each stream about every ten seconds, which keeps a phone's
radio from resting on mobile data; fewer heartbeats for a background listener would be a change
to the Hub's sync protocol and is not made here.

**Accessibility basics.** The keys of the keys row are buttons of at least 48 dp each way with
spoken names ("Left", "Control C", "Backspace", "Typing key by key. Switch to a line at a time");
the terminal's text is readable by a screen reader as text; sizes follow the system font size
except the terminal's own text, which is fitted to its columns. Not done: a TalkBack walk-through
by a person, a contrast audit, a large-text check of every screen.

| Run | Result | Serves |
|---|---|---|
| `testDebugUnitTest`: 19 from before, and the Hub proof against a loopback server (real Hub, impostor with the public key, recorded answer, another key) | 23 pass | gates 3, 6 |
| `connectedDebugAndroidTest` on the tablet (the whole S5–S10 flow, now behind the proof) | 2 pass (the idle-data test is skipped without its argument) | gates 2–10, 12, 13 (device) |
| The idle-data test with `idleSeconds=150`, bytes counted on the host | table above | gate 14 |
| `lintDebug` | 0 errors, 1 warning (no x86_64 build for ChromeOS) | gate 1 |

**Limits, stated.** No second reviewer; the backup and transfer exclusion and the recent-apps
picture were not exercised on a device; battery not measured; the app lock is not built.

## S12 preparation (2026-12-09): release build and install guide (not the release)

Done without the owner's OK because it publishes nothing: on `feature/m10-s12-prep`, not pushed.

- `assembleRelease` builds. The release key is read from a properties file outside the
  repository (`-Poptermix.signing=<file>` or `OPTERMIX_SIGNING`); without it the APK is unsigned,
  which is what CI now builds as well (gate 1, "debug and release").
- Smoke test of the release build on the owner's tablet, **signed with a throwaway test key, not
  the release key**: it installs, starts in 3.7 s and shows the pairing screen; the manifest in
  the APK has cleartext traffic off, backup off, the data extraction rules, and only the launcher
  activity exported by the app (one library receiver, the profile installer's, is exported and
  guarded by the system's DUMP permission). Uninstalled afterwards. The device tests were not run
  against the release build.
- `docs/ANDROID-APP.md`: install from the APK, pairing, use, notifications, a lost device, limits,
  building and signing.

**Waiting for the owner (S12 proper):** the release key (made on this host, with an encrypted
backup the owner keeps: it needs a passphrase from the owner), version 0.10.0, the Hub image,
the container upgrade drill, `REA_HUB_MOBILE` in the CasaOS file, the live Hub upgrade, the
merge and the published release. Also open: a test on the owner's phone (gate 16 names both
devices).

## S12 result (2026-12-09): release 0.10.0 prepared (not published)

The owner said go ahead with S12 ("Sari pannu", after PR #69 was green). Newly executed on
`release/0.10.0`:

- **Version 0.10.0** in every manifest and lock file, the web package and the Android app;
  THIRD-PARTY-NOTICES regenerated (`bun scripts/notices.ts`); CHANGELOG.
- **Deployment.** The CasaOS file names `optermix-hub:0.10.0-uid1000` and sets
  `REA_HUB_MOBILE: "1"` (phones still need the owner's switch); the self-host files name 0.10.0
  and `REA_HUB_MOBILE` (default 0); `restore.sh` names schema 3; SELF-HOST-DEPLOYMENT and a new
  MIGRATION-GUIDE section (0.9.x to 0.10.0, with the rollback).
- **Upgrade drill (gate 15)**, `scripts/m10-upgrade-drill.sh`, the real 0.9.0 image and the 0.10.0
  image built from this tree, the tile's container settings, throwaway data:
  **24 pass, 0 fail** ([evidence/m10/s12/drill.json](evidence/m10/s12/drill.json)): same Hub
  id, key fingerprint and `hub.key`; the 0.9.0 session still valid and sign-in works; schema 3;
  the pre-upgrade copy `gateway-v2-<UTC>.db` (0600, schema 2); phones allowed by the environment
  and off until the owner turns them on; 0.9.0 refuses the migrated database; rollback with the
  copy under 0.9.0 (same identity, the session valid again); upgrade again. The fixture's files
  and the live container were unchanged. A first run read the schema while the Hub was running
  and saw 2 (the new header was still in the write-ahead log): the drill now reads it after the
  stop; that run is kept as `drill-first-run.json`.
- **Release signing key (decision 5).** Made on this host with `scripts/m10-release-key.sh`
  (RSA 4096, until 2056), outside the repository, readable by the owner's account only; its
  certificate fingerprint is in docs/android/RESERVED-IDS.md. **The encrypted backup is the
  owner's step** (the passphrase must not pass through the assistant).
- **Signed APK.** `assembleRelease -Poptermix.signing=…`: `app-release.apk`, 0.10.0, signature
  scheme v2, one signer whose certificate SHA-256 is the key's. Installed on the owner's tablet
  and started (the activity manager reported it started; the tablet was locked, so the screen
  itself was not seen), then uninstalled.

**Waiting for the owner:** the key backup; a test on the owner's phone (gate 16 names phone and
tablet); the merge and the published v0.10.0 release (GitHub release with the APK, the Hub image);
the live Hub upgrade (CasaOS tile, with backups first, as in MIGRATION-GUIDE).

## S12 addendum (2026-12-09): three faults found by checking the design canvas against the code

The UI/UX canvas (design/uiux-v1, now "OpTermix - UI/UX v1") was compared screen by screen with
the code. That reading found three faults in the release candidate; all are fixed on
`release/0.10.0`.

| Fault | Fix | Newly run |
|---|---|---|
| **Phone width: "Take control" squeezed to a sliver.** On one header line the note ("Watching · … controls it") was measured first; at about 390 dp the button got what was left and its text wrapped a letter per line. The app had only run on a tablet | The terminal header takes two lines below 600 dp (name and button; then the note and the size); at 600 dp and wider the note gives way before the button. The Hub panel's two buttons go under each other where they do not fit | `PhoneLayoutTest` on the tablet, the screen drawn 360 dp wide: the button is one line (109 × 40 dp), the note has its own line, the keys row, the line field and Send fit: 2 pass. The whole pairing flow again: 2 pass. Pictures: [evidence/m10/s12/shots/](evidence/m10/s12/shots/) |
| **Web Home showed a paired phone as "android 14 mobile" with a desktop icon** (Pair a device and My devices were right) | Home uses the same `deviceType()` and `deviceIconName()` | `m10-phone` (chrome, sandbox Hub) now also checks Home's card: 1 pass |
| **CI: the 0.8.0 upgrade jobs took only 0.9.x** (two harness checks, a package file pattern, one check in the apt leg) | They accept 0.10.x | the Linux upgrade job's apt leg failed on the first 0.10.0 run for that reason; the rest of CI was green (12 of 13) |

Also seen and left as it is for 0.10.0: the desktop app's own "My devices" list shows paired
desktops only (the registry the Hub sends a connector has no phones); phones and tablets are
listed, and revoked, in the web app. A phone was still not in hand: the phone-width test draws
the phone's layout on the tablet.

## S12 addendum 2 (2026-12-10): the design leads; the Android app follows UI/UX v1

The owner's decision on seeing the canvas of the first addendum: the UI/UX v1 design was the
better one, and a canvas redrawn to mirror the code is not wanted. So:

- **The canvas is the UI/UX v1 design again**, under the name OpTermix (the product's name and the
  page names; nothing else differs from the 0.8.0 canvas). `design/uiux-v1` in the repository is
  the same files.
- **The Android app's screens were redone to that design** (its Mobile and Tablet pages): the
  graphite grounds and the teal accent, a line icon for each place, four tabs (Spaces, Agents,
  Machines, Settings; a rail on a tablet in landscape), a coloured letter tile for each space,
  pills for states, amber cards for Needs You. What the app does is unchanged; how it is laid out
  and how it looks changed.

| What the design shows | In the app (0.10.0) |
|---|---|
| Spaces, grouped by machine, with a state dot | Yes. A machine's terminals are grouped by the space the desktop placed them in; the space's name and its tabs' names are read from the machine's layout document (`GET /machines/{id}/workspace`, already on the phone's route list; read again when the layout's version changes). A terminal in no space is its own row |
| Agents: Needs you, then running agents | Yes: the Hub's Needs You items, then every other terminal whose agent reports a state (working, done, idle) or is a known agent program |
| Machines | Yes: each machine with its state, and this device. Paired devices of other people's are not listed: the Hub does not send a phone the device list |
| A terminal with tabs, the agent's question above the keys, a keys row | Yes: the other terminals of the same space are tabs; the agent's own words stand above the keys; "Take control" has its own bar at the bottom (this replaces the two-line header of the first addendum: the button no longer shares a line with the name at any width) |
| Settings as rows with icons | Yes: server connection (with Check), Hub key, this device, notifications, about, Forget this Hub |
| Sign in with a user name and password, a passkey | **No.** The device is paired with a code and approved by the owner; no password is typed into the app. Open question to the owner |
| A QR code to pair | **No** (not built) |
| Approve / Deny, Yes / Always / No | **No.** The Hub takes no answers from a phone (decision of S9): the person opens the terminal, takes control and types the answer |
| Start an agent, add a machine, search, new space | **No** (not built for the phone) |

**Newly run on the owner's Galaxy Tab A8 (Android 14) against a sandbox Hub built from this tree:**

- The whole flow with the new screens: pairing after the owner's approval, the Hub's proof,
  notifications, watching, taking control, typing by line and by key, Needs You on the Agents
  tab, rotation between one and two panes, resuming, revoking, forgetting: 2 pass.
- `ScreensTest` (new): every screen drawn with sample data at a phone's size (390 dp wide) and as
  a tablet in landscape, checked for what must be on it: 4 pass. `PhoneLayoutTest` (360 dp): 2
  pass. The idle-data test is skipped without its argument, as before: 8 pass, 1 skipped, 0 fail.
- JVM unit tests 28 pass (5 new: agent states, space names, rows, times). Lint: 0 errors, 1 warning
  (the known one).
- Pictures of every screen: [evidence/m10/s12/shots/](evidence/m10/s12/shots/).

**Not done, said plainly:** no phone was in hand (the phone's layout is drawn 360 and 390 dp wide
on the tablet). Spaces with names were checked with sample data and with the protocol's fixture
document, not against a real desktop's layout (the sandbox Hub's own terminals sit in no space).
The idle data use (about 0.4 MB a day) was not measured again; the app now also listens for
layout changes and reads a machine's layout document when it changes, while it is on screen. The
fonts are the device's own (the design names Inter and JetBrains Mono).

## Release 0.10.0 (2026-12-09 UTC): published, and the live Hub upgraded

The owner approved, in this order: merging PR #70 and publishing v0.10.0, then the upgrade of the
live Hub, then installing the app on the tablet and pairing it with that Hub.

| Step | Result |
|---|---|
| CI on the release tree | 13 of 13 jobs green on `6a9b9983`; the merge commit `5b9985f6` has the same tree |
| Merge and tag | PR #70 merged; tag `v0.10.0` on `5b9985f6` |
| Android | `OpTermix-0.10.0.apk` built from the tag and signed with the release key (APK signature v2; certificate SHA-256 as in [android/RESERVED-IDS.md](android/RESERVED-IDS.md)); SHA-256 `de6ad7b82a53c1d8ad11e975b754f04417c8b234995b338490e1284c943dc6d3` |
| Windows | workflow `release-windows` on the tag (run 48401893048): `OpTermix-0.10.0-x64.msi` `b9de6c1a…`, `.zip` `3f585b0b…`; both checked against `SHA256SUMS-windows.txt` after download |
| Linux | built on this host from the tag: `optermix_0.10.0_amd64.deb` `486b6073…`, `OpTermix-0.10.0-linux-x86_64.tar.gz` `88d258bc…`, the manifest; `SHA256SUMS.txt` verified |
| GitHub release | `v0.10.0` published 2026-12-09T21:29Z with ten files; the APK and the deb were downloaded from the published release and matched their checksums |
| Hub image | `optermix-hub:0.10.0-uid1000` built from the tag with the capped builder (reports `optermix-hub 0.10.0`; revision label `5b9985f6`). Not pushed to a registry |
| Drill with that image | 0.9.0 → 0.10.0 → back → again, on throwaway data: 24 pass, 0 fail ([evidence/m10/release/drill.json](evidence/m10/release/drill.json)) |
| Live Hub: backup | before anything changed: database (schema 2), `hub.key`, the workspace and the tile's compose file, in a private folder on the host; checksums verified |
| Live Hub: upgrade | applied 2026-12-09T20:52:28Z; healthy ten seconds later on `optermix-hub:0.10.0-uid1000`; the same `hub_id` and Hub key fingerprint as before; the Hub wrote its own pre-upgrade copy `backups/gateway-v2-20261209T205231Z.db`; the public address answers as 0.10.0; a backup of the new state (schema 3) was taken. `optermix-hub:0.9.0-uid1000` is kept: with the copy it is the way back |
| Tablet | the signed APK installed over adb on the owner's Galaxy Tab A8 and opened. The owner turned on "Allow phones and tablets", paired it with the live Hub and reported that the app's tabs appeared (the owner's report; the pairing itself was done by the owner in the web app, as designed) |

Found on the way: `scripts/m10-release-key.sh backup` failed in an SSH terminal ("Inappropriate
ioctl for device": gpg's agent could not ask for the passphrase while the archive was piped in).
gpg now asks on the terminal itself, and the script opens the file again with a second typing of
the passphrase, so a typing mistake shows at once. Checked with a dummy key and a dummy
passphrase (both outcomes); the owner then made the real backup.

Still open: a test on a phone; the names of spaces against a real desktop's layout; whether the
apps get a sign-in or a QR code (the owner's decision).

## After 0.10.0 (for 0.11.0): QR pairing, the welcome's choice, synchronization, Get the apps

The owner asked (2026-12-10) for a sign-in by connecting to the server and a stand-alone choice on
the first screen, for QR pairing with the synchronization that goes with it, for one Download
button in every app that shows all apps, and how invitations would work. Asked what each should
mean, the owner decided:

| Question | Decision |
|---|---|
| How an app signs in to the server | **A code or a QR code only.** No password is typed into an app |
| Stand-alone | **A choice of the desktop apps** ("Use this computer only"). A phone or tablet needs a Hub and shows the Hub connection only |
| Where the apps are downloaded from | **The project's release page on GitHub** |

Invitations (more than one person on a Hub) are design only and were not built: they need each
person's terminals and files kept apart first, which the Hub does not do.

| Built | Where | Newly run |
|---|---|---|
| **The pairing QR code.** Pair a device draws the window's code as a QR code beside it (`optermix://pair?v=1&h=…&c=…&k=…`: the address, the code, the Hub key's fingerprint). The Android app scans it (CameraX, ZXing on the device), which only fills the form; it then pairs only with the Hub whose key the code named | web `core/pairing-link.ts`, `ui/qr.ts`, `pages/pair.ts`; android `core/PairLink.kt`, `core/QrDecode.kt`, `ui/Scan.kt`; ADR-21 amendment; threat 41 | web unit 3; `m10-phone` (chrome) reads the QR code back from the page: 1 pass; android unit `PairLinkTest` 5; on the tablet with a sandbox Hub: a code naming another key sends nothing, the Hub's own code pairs: 1 pass |
| **Synchronization** in the Android app: whether the lists are current, Sync now, what syncs and what never does | android `ui/Settings.kt`, `HomeViewModel.syncNow` | `ScreensTest`; the flow test presses Sync now against the sandbox Hub and the lists are current again |
| **The welcome's choice** on the desktop: "Use this computer only" or "Connect to your Hub" (Settings > Ecosystem opens when the welcome ends), with what syncs and what never does | `defaults/frame/welcome/main.js` (a fifth page, second in order) | `mods::render_tests::local_state_and_overlay_initial_descriptions` 1 pass (five pages, the choice, the Hub chosen); all 97 mod render tests pass |
| **Get the apps**: Windows, Linux, Android (files of the app's own release on GitHub) and the web app | web `/apps` (account menu, Home, Pair a device); android Settings; desktop Settings > Ecosystem (a tab when paired, "Show" when not); one fixture names the files for all three | web unit 2 and `m10-phone` (chrome) checks every link: 1 pass; android unit 2; `scripts/ecosystem.test.ts` 1 |
| **Open-source licences** in the Android app (Settings > About): the 153 libraries of the release build with their licences, and the licence texts | `scripts/android-notices.py` writes `android/app/src/main/assets/third-party-notices.txt` from the release build's dependency list and each library's published licence | `ScreensTest` opens the page; `--check` says the file is current |

Found on the way, and fixed:

- **A device test run removed the owner's paired app from the tablet** (2026-12-10). Debug and
  release builds had one package name; the test run replaced the released app and removed it on
  finishing. A debug build is now `com.optermix.app.debug`. The released 0.10.0 was installed
  again; the owner pairs again and revokes the old entry (its key no longer exists).
- **The 31 script tests of Settings > Ecosystem had not run since 0.9.1**: the harness lacked what
  the settings page imports since that sync (0 of 31 passed; CI does not run the script tests).
  They pass again (32 with Get the apps) and are in `test:scripts`.
- **The 0.10.0 APK carries no list of the software inside it.** The page above adds it from 0.11.0.

Device tests on the Galaxy Tab A8 (Android 14) with a sandbox Hub built from this tree, one run:
11 tests, 10 pass, 1 skipped (idle data, as before), 0 fail. JVM unit tests 35 pass. Lint 0 errors.
Web unit tests 141 pass. Pictures: [evidence/m10/s13/shots/](evidence/m10/s13/shots/).

**Not tested, said plainly.** The camera itself: reading a picture is tested with generated
pictures, the pairing that follows with the text a scan gives, but no camera has yet read the code
off a screen; the owner tries it once 0.11.0 is installed (done after the release, see "Release
0.11.0" below: the scan works). No phone was in hand. The web tests ran
in Chrome here (CI runs the other browsers). The desktop welcome and Get the apps were checked by
their render and script tests, not by hand in a window. The release APK's size with the camera
libraries was not measured (the debug APK is 53 MB).

### 0.11.0 prepared (the owner's go-ahead of 2026-12-10 covers the version, the merge, publishing and the live Hub)

Version 0.11.0 in the five crates, the web app and the Android app (version code 1100; 0.10.0
was 1); the changelog; the CasaOS and self-host files (the image tag only); the migration guide
(0.10.x to 0.11.0: no change of the database, the way back is the 0.10.0 image); the upgrade
drill knows 0.10.x to 0.11.x; the upgrade harness and CI accept 0.11.x. CI fetches the Android
libraries first with waits between tries (Maven Central answered a runner 429 and failed the
first run of this branch before the build began), and checks that the list of software inside
the app is current.

### Release 0.11.0 (2026-12-10 UTC): published, and the live Hub upgraded

| Step | Result |
|---|---|
| CI on the release tree | The first run of the release commit failed in three jobs, all from the preparation and none from the product: the Android job called a Gradle task that does not exist (my retry step), and both desktop jobs said the third-party notices were not regenerated for the new version. Fixed; 13 of 13 green on `7fbd6e85`; the merge commit `b1a2955e` has the same tree |
| Merge and tag | PR #72 merged; tag `v0.11.0` on `b1a2955e` |
| Android | `OpTermix-0.11.0.apk`, signed with the release key (v2; the certificate of [android/RESERVED-IDS.md](android/RESERVED-IDS.md)), version code 1100, 41 MB; SHA-256 `1849324e…`. Its terminal engine is byte for byte the one of 0.10.0 |
| Windows | workflow `release-windows` on the tag (run 48432700853): the MSI `de07a957…` and the ZIP `745587e9…`, both checked against `SHA256SUMS-windows.txt` after download |
| Linux | built on this host from the tag: the deb `89486bc0…`, the tar.gz `cb3c308c…`, the manifest; `SHA256SUMS.txt` verified |
| GitHub release | `v0.11.0` published 2026-12-10T00:17Z with ten files; the APK, the deb and the MSI were downloaded from the published release and matched their checksums; the five addresses "Get the apps" builds for 0.11.0 answer |
| Hub image | `optermix-hub:0.11.0-uid1000` from the tag with the capped builder. The host was busy with the owner's own work: `scripts/heavy.sh`'s watchdog stopped the build twice (load 14 to 15) and it finished on the third start |
| Drill with that image | 0.10.0 -> 0.11.0 -> back to 0.10.0 on the same data -> 0.11.0: 23 pass, 0 fail ([evidence/m10/release-0110/drill.json](evidence/m10/release-0110/drill.json)) |
| Live Hub | backup first (schema 3, `hub.key`, the workspace, the tile's compose file; checksums verified); applied 2026-12-10T00:13:07Z; healthy ten seconds later on `optermix-hub:0.11.0-uid1000` with the same `hub_id` and key fingerprint and phones still allowed; no migration; the public address answers as 0.11.0 and serves `/apps`. `optermix-hub:0.10.0-uid1000` is kept: applying the 0.10.0 file again is the way back |
| Tablet | 0.11.0 installed over 0.10.0 over adb (the same signing key). The camera scan against the live Hub's QR code is the one step no test covers: the owner tried it on 2026-12-10 and reports that the scan works (their report; it was not watched from here) |

After the release (not in 0.11.0): the owner's phone turned out to be a Galaxy J8 with Android 10
and a 32-bit system, which the app (Android 13, 64-bit) does not install on. The owner chose to
support Android 10 and 32-bit phones in the next version; that work is on its own branch.

## After 0.11.0: Android 10 and 32-bit ARM phones (2026-12-10)

The owner's phone is a Samsung Galaxy J8 (SM-J810G): Android 10 (API 29) on a 32-bit system
(`armeabi-v7a` only). 0.11.0 does not install on it. The owner's choice: release 0.11.0 first,
then support Android 10 and 32-bit phones in the next version and test on this phone. Decision 4
is changed accordingly; the reasoning and what differs below Android 13 is the amendment of
2026-12-10 to ADR-21 ([ARCHITECTURE-DECISIONS.md](ARCHITECTURE-DECISIONS.md)).

### What changed

| Area | Change |
|---|---|
| Build | `minSdk` 33 -> 29. The APK carries `arm64-v8a` and `armeabi-v7a`; `android/native/build-vt.sh` builds libghostty-vt for both (API 29). A release-variant APK is 43.3 MB (0.11.0: 41.1 MB). CI checks that both builds of the engine are in the debug and the release APK |
| Terminal engine | `android/native/vt_abi.zig` (new) makes the one call that hands the library a structure by value; see the first finding below. `vt_jni.c`'s self-test now fails on a wrong screen; `android/native/selftest.sh` (new) runs it on a connected device |
| Device key | below Android 12 the key store says only whether a key is inside secure hardware: such a key is reported as `android-tee`, a software key is refused as before |
| Recent apps | below Android 13 a released build marks its window secure (no picture in the recent-apps list, and no screenshots of the app there) |
| Backups | `full_backup_content.xml` (new) excludes everything for Android 10 and 11, which do not read the data extraction rules (`allowBackup` is false as before) |
| Notifications | no permission is asked for below Android 13 (there is none) |
| Layout | the second pane needs 480 dp of height as well as 840 dp of width: a phone held sideways (845 x 372 dp on the J8) keeps one pane |
| Take control | the button is off until the terminal's stream is open (third finding) |
| State | the view models' state is handed to the screen on the main thread, said outright (`collectAsStateWithLifecycle(context = Dispatchers.Main.immediate)`; fourth finding) |
| Texts | "Android 10 or later" in the app (Get the apps), the web app (Apps) and the desktop (Settings > Ecosystem > Get the apps); guide, changelog, security notes |

### Found on the phone

| Finding | Cause | What was done |
|---|---|---|
| **The app crashed when a terminal opened** (a fault in native code, `SIGSEGV` at address `0xb14`, in the stream's thread) | `ghostty_formatter_terminal_new` takes its options (a structure of 40 bytes on a 32-bit system) by value. On 32-bit ARM clang follows the ARM procedure call standard and puts the first word in register r3 and the rest on the stack; the library, built by Zig 0.16, reads the whole structure from the stack. It saw every field four bytes off: plain text came back as HTML, and the "selection" pointer was whatever lay beyond the arguments (the crash address is that value plus 8). Found from the crash address, the disassembly of both sides and a small program on the phone. The 64-bit build, the only one released, is right: both compilers agree there | The call is made from Zig (`vt_abi.zig`, built by the same compiler as the library, so both sides agree whatever that compiler does); C passes the options by address. The adapter refuses options whose size is not the one it knows, so a later change of the header cannot go unnoticed. `VtEngineTest` (device test, new) reads a known stream back on the device's own processor; the self-test program passes on both devices |
| **adb over USB to the phone drops as soon as a file is sent** (an install ends in "device offline"; even 2 MB) | the cable or the port, not the app: commands without a file work | the phone's tests run over adb on Wi-Fi (`adb tcpip 5555`), which is turned off again after each run |
| **Take control did nothing when pressed in the first moment after a terminal opened** (the flow test failed on both devices in one run; the phone's report showed the terminal still watched, with no answer and no message; the tablet's report of that run was replaced by the next run before it was read) | the button was shown as soon as the screen was, but the request is sent on the terminal's stream, which did not exist yet: the press was lost. In 0.10.0 and 0.11.0 too | the button is off until the stream is open (`OpenTerminal.live`), `takeControl()` asks only then, a screen test covers both states, and the flow test waits for the button to be on |
| **A frame of the screen ran on a network thread** in one phone run ("Detected multithreaded access to SnapshotStateObserver") | the view models change their state on OkHttp's threads; under the UI test rule the composition has no dispatcher of its own, and the collector resumed on the thread that made the change. The released app has the main dispatcher there | the three collectors in `MainActivity` name the main thread themselves |
| The flow test granted the notification permission on Android 10 | there is none before Android 13 | the test grants it only where it exists |
| The flow test expected two panes for any landscape screen 840 dp wide | the test's own rule was older than the app's | it uses the app's rule; the picture is `App-Landscape-One-Pane` on a phone |
| The flow test could not press Forget this Hub on the phone | the button is below the fold on a phone and the test did not scroll | it scrolls first |
| A press of Pair this device missed after typing, once | on a real phone the form moves while the keyboard slides in | the screen test presses until one arrives |

### Results

Newly run on 2026-12-10, the last run on each device, on the tree of this commit, against a
sandbox Hub built from it ([evidence/m10/android10/tests.json](evidence/m10/android10/tests.json),
pictures from the phone in [evidence/m10/android10/shots/](evidence/m10/android10/shots/)):

| | Result |
|---|---|
| Galaxy J8 (Android 10, 32-bit), over adb on Wi-Fi | 13 device tests: 11 pass, 2 skipped (idle data, which runs only when asked for; the tablet layout), 0 fail. Pairing with a typed and with a scanned code, a wrong code, notifications on and a notification while the app is off screen, watching a terminal, Take control, a typed line, direct keys, rotation, Sync now, a false Hub key, revoked by the owner, Forget this Hub |
| Galaxy Tab A8 (Android 14, 64-bit) | 13 device tests: 12 pass, 1 skipped (idle data), 0 fail. The released 0.11.0 app stayed installed |
| Engine self-test (`selftest.sh`) | "selftest ok" on both devices |
| Secure window on Android 10 | on the J8 a release-variant build (signed with the Android debug key for this check, then removed) has the secure flag on its window and a screen capture over adb returns no picture; a debug build is captured |
| JVM unit tests | 35 pass |
| Lint | 0 errors, 1 warning (no x86_64 build for ChromeOS; informational) |
| Web unit tests | 141 pass |
| Desktop script tests (`scripts/ecosystem.test.ts`) | 32 pass |

Before the last run the phone's runs failed, one cause at a time, in the order of the table above.

**Not tested:** a camera reading the pairing QR code on the phone; the recent-apps list looked at
by eye; an Android 11, 12 or 13 device; another 32-bit device; a build signed with the release
key on the phone (it comes with the release). The version is still 0.11.0 in the tree: the
number and the release are their own step, with the owner's go-ahead.

### Found by the owner: the web app's pages did not scroll (2026-12-10)

The owner paired the tablet with the live Hub (0.11.0) by scanning the QR code: the scan works.
On the web side, "Approve device" lay below the browser window and the page could not be
scrolled; they reached the button only by zooming the browser out.

| | |
|---|---|
| What was wrong | No page of the web app scrolled, at any window size. A page was as tall as its content (Pair a device with a request: 1242 px in a 1440 x 900 window), the body does not scroll by design, and whatever lay below the window could not be reached. Pair a device grew past a laptop's window with the QR code of 0.11.0; Home, Settings and Get the apps are cut the same way in a small window |
| Cause | The rule that gives the routed page the height left under the top bar (`.content > :not(router-outlet):not(.offline)`) was in the shell component's own styles. Angular scopes those to the shell's own elements, and a routed page is not one of them: the rule matched nothing. It has been there since the web UI of 0.8.0 |
| Why no test saw it | Playwright scrolls an element into view by script before it clicks it, and that works on a box that does not scroll for a person. Every browser test that clicked below the fold passed (their window is 1440 x 900, and Pair a device with a request is taller than that too) |
| Fix | The rule is in the global stylesheet (`web/src/styles.css`, `rea-shell .content > ...`), where it reaches the page. Nothing else changes: `.page` was written to scroll inside that height all along |
| Also | A request that arrives on Pair a device is brought into view by itself (once; calm when the system asks for reduced motion): it appears under the window's card, which fills a laptop's window, so nothing seemed to happen when the device had entered the code |
| Test | `web/e2e/m10-scroll.spec.ts` (new) measures the page's box and turns the mouse wheel itself, never letting Playwright scroll: five pages take the height the window leaves and scroll inside it. Run against the styles of 0.11.0 it fails (the page is as tall as its content); with the fix it passes. `m10-phone` now also checks, on the request it makes anyway, that the request is in view when it arrives and that "Approve device" is reached with the wheel at 1366 x 625, 1024 x 640 and 412 x 780 with nothing lying over it |

Newly run on 2026-12-10 against a sandbox Hub serving this tree's web build. In Chrome, the
whole list: 27 browser tests, 19 pass, 8 skipped (they need a connector binary or an SSH fixture,
which this run did not give them), 0 fail, with the phone and tablet layouts (`m08-mobile`) and
the workspace's responsive layouts. After the last change of the tests (below), `m10-scroll`,
`m10-phone` and `m08-mobile` in Chrome: 7 pass; `m10-scroll` and `m10-phone` in Firefox: 3 pass.
Web unit tests: 141 pass. CI runs every spec in Chrome, Firefox and WebKit.

The first CI run of the fix failed in one job, through the new test and not the fix: the spec
made a pairing request of its own in each of the three browsers, and the Hub refuses the sixth
request from one address in ten minutes (429, as it should). The check of "Approve device" now
rides on the request `m10-phone` makes, so the tests ask the Hub for no more than before.

The live Hub still serves 0.11.0: there the pages do not scroll until the next release is
installed (zooming out, or a larger window, reaches what is cut off).

### Release 0.12.0 prepared (2026-12-10)

The owner's go-ahead for both pull requests and the release ("sari pannu", 2026-12-10) after the
record of 0.11.0 (#73) and this work (#74) were green in CI. Prepared as its own step, as before:
the version is 0.12.0 in the five manifests and their lock files, the web app and the Android app
(version code 1200); the third-party notices are regenerated; the CasaOS and self-host files name
`optermix-hub:0.12.0`; [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md) has the section "0.11.x to
0.12.0" (no change of the database; the way back is the 0.11.0 image). The version checks of the
upgrade tests and of CI no longer list each release (0.9.x and every later 0.x pass), and the
upgrade drill takes any pair of releases from 0.10 on, so the next release edits neither.

### Release 0.12.0 (2026-12-10 UTC): published, and the live Hub upgraded

| Step | Result |
|---|---|
| CI on the release tree | 13 of 13 green on `4d3c997c`. Before it, one run of the scrolling fix failed in `web-gateway` through its own new test (a sixth pairing request from one address in ten minutes, refused by the Hub as it should); the test was changed, not the fix |
| Merge and tag | #73 (the record of 0.11.0) and #74 merged; tag `v0.12.0` on `4183ca9c`, whose tree is the tested one |
| Android | `OpTermix-0.12.0.apk`, signed with the release key (v2; the certificate of [android/RESERVED-IDS.md](android/RESERVED-IDS.md)), version code 1200, Android 10 or later, `arm64-v8a` and `armeabi-v7a`, 43.3 MB; SHA-256 `e7c2a4f0…` |
| Windows | workflow `release-windows` on the tag (run 48483402971): the MSI `807283df…` and the ZIP `a3abc795…`, both checked against `SHA256SUMS-windows.txt` after download |
| Linux | built on this host from the tag: the deb `527a049a…`, the tar.gz `ddaec389…`, the manifest; `SHA256SUMS.txt` verified |
| GitHub release | `v0.12.0` published 2026-12-10T06:21Z with ten files; the APK, the deb and the MSI were downloaded from the published release and matched their checksums; the five addresses "Get the apps" builds for 0.12.0 answer |
| Hub image | `optermix-hub:0.12.0-uid1000` from the tag with the capped builder (first start); it carries the stylesheet with the page-height rule |
| Drill with that image | 0.11.0 -> 0.12.0 -> back to 0.11.0 on the same data -> 0.12.0: 23 pass, 0 fail ([evidence/m10/release-0120/drill.json](evidence/m10/release-0120/drill.json)) |
| Live Hub | backup first (schema 3, `hub.key`, the workspace, the tile's compose file; checksums verified); applied 2026-12-10T06:03:24Z; healthy ten seconds later on `optermix-hub:0.12.0-uid1000` with the same `hub_id` and key fingerprint and phones still allowed; no migration; the public address answers as 0.12.0 and serves the new stylesheet. `optermix-hub:0.11.0-uid1000` is kept: applying the 0.11.0 file again is the way back |
| Tablet | 0.12.0 installed over 0.11.0 over adb (the same signing key) |
| Phone | the released 0.12.0 installed on the Galaxy J8 for the first time (over adb on Wi-Fi, turned off afterwards): it runs as `armeabi-v7a`, opens, and its window carries the secure flag (`81812100`) |
| By hand, the owner | after the upgrade the owner paired **both** devices with the live Hub by scanning the QR code with each device's camera (the phone on Android 10, the tablet on Android 14), and had already revoked the tablet's old entry. Their report; not watched from here. This closes "a camera reading the pairing QR code on the phone" from the list of what was not tested |

Still not tested: an Android 11, 12 or 13 device; another 32-bit device; the recent-apps list
looked at by eye.

