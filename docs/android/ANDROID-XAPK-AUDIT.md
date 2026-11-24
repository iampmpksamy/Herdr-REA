# Android XAPK audit (Milestone 03)

Reference: the person's own copy of the Herdr mobile app as an XAPK in the read-only
`reference/` folder. Nothing from it (APK, XAPK, decompiled code, assets, signing material)
is committed to this repository; this file records observations only.

## Scope and method

| Item | Done | How |
|---|---|---|
| Static: package, manifest, permissions, components, signing | yes | Craft Anything `android_package_show` (built-in parser) — `ev_a1651469…` |
| Static: class inventory (names only) | yes | `android_classes_find` "dev.herdr" (79 classes) `ev_7cecdaa3…`, "ssh" (511 classes) `ev_ad559b3a…` |
| Static: archive inventory | yes | `core_archive_show` on the XAPK and base APK |
| Decompiling method bodies | no | not needed for the architecture questions; avoids copying proprietary code |
| Dynamic (emulator / device) | **BLOCKED** | no Android SDK, emulator, Java or device on this PC; installing them is a system change that needs the person |
| Network interception | not done, by rule | the brief forbids intercepting private sessions or bypassing pinning |

Recorded finding: `fnd_3` (Craft Anything investigation).

## Identity

| Field | Value |
|---|---|
| Package | `dev.herdr.mobile` |
| Version | 0.4.3 |
| SDK | min 24 (Android 7.0), target 36 |
| Signing | APK Signature Scheme v2 and v3, verified cryptographically (certificate trust not judged) |
| DEX files | 6 (38 471 classes) |
| Native code | no ABI folder in the base APK (split APKs carry the ABI-specific parts) |
| Runtime | React Native with Expo modules (Hermes bytecode bundle); also AndroidX / Compose libraries |
| Licensing | Google Play licensing (`com.android.vending.CHECK_LICENSE`) and PairIP `LicenseActivity` |

## What this means for Herdr REA

- The mobile client talks **directly over SSH** from the phone (its own `dev.herdr.ssh` module),
  not through a cloud relay: see [ANDROID-CONNECTIVITY-ANALYSIS.md](ANDROID-CONNECTIVITY-ANALYSIS.md).
- Its protections (PairIP, Play licensing, certificate pinning) were **not** bypassed, modified
  or re-signed; no credentials were extracted.
- Everything Herdr REA builds for Android later is designed from the public herdr-core protocol
  ([../CROSS-PLATFORM-PROTOCOL.md](../CROSS-PLATFORM-PROTOCOL.md)), not from this app's code.

See also: [ANDROID-PACKAGE-INVENTORY.md](ANDROID-PACKAGE-INVENTORY.md),
[ANDROID-PERMISSIONS-REPORT.md](ANDROID-PERMISSIONS-REPORT.md),
[ANDROID-UI-UX-MAP.md](ANDROID-UI-UX-MAP.md), [ANDROID-FEATURE-PARITY.md](ANDROID-FEATURE-PARITY.md),
[FUTURE-ANDROID-ARCHITECTURE.md](FUTURE-ANDROID-ARCHITECTURE.md).
