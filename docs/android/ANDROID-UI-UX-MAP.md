# Android UI/UX map

**Status: PARTIAL.** The reference folder has no screenshots of the mobile app, and the app could
not be run here (no Android SDK, emulator or device: BLOCKED). The screens below are inferred from
the manifest, the native modules it ships, and the desktop app's model; none is a screenshot.

| Inferred screen / flow | Basis | Confidence |
|---|---|---|
| Launch / license check | `LicenseActivity` (PairIP), `MainActivity` launcher | observed component, inferred flow |
| Machine list and "add machine" | `SshConnectionConfig`, `SshEndpoint` classes | inferred |
| Host-key confirmation (trust on first use, then pinned) | `PinningVerifier` | inferred |
| Remote setup: install the core/bridge on Unix or Windows | `installUnixBridge`, `installWindowsBridge`, `MinisignVerifier`, `checksum` | inferred |
| Spaces → tabs → terminal view (React Native, WebView-backed terminal) | `RNCWebViewFileProvider`, React Native host | inferred |
| Attach photo / crop | image picker + CanHub cropper activities | observed components |
| Voice input | `RECORD_AUDIO` permission | inferred |
| Biometric unlock of saved keys | `USE_BIOMETRIC` | inferred |
| Deep link open (`herdrmobile://…`) | intent filter on `MainActivity` | observed |

## Mapping to Herdr REA desktop

| Mobile (inferred) | Herdr REA desktop (built) |
|---|---|
| Machine list | sidebar machine groups, Settings → Machines (with Diagnose, M03) |
| Host-key pinning | herdr-core / OpenSSH `known_hosts`, strict ([../SSH-SECURITY-MODEL.md](../SSH-SECURITY-MODEL.md)) |
| Bridge install | `hc machine add --install` / Update (only when the person chooses) |
| Terminal view | GPUI terminal panes |
| Files / editing | Files panel + editor, local and remote (M03) |

To complete this map: run the app on an emulator the person approves (Android Studio, a Play
Store system image, the person's own account), and capture each screen. That is a system install,
so it waits for the person.
