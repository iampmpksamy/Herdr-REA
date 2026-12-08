# Future Android architecture (OpTermix)

A design, not code. Clean-room: built from herdr-core's public protocol
([../CROSS-PLATFORM-PROTOCOL.md](../CROSS-PLATFORM-PROTOCOL.md)), not from the reference app.

## Layers

| Layer | Choice | Why |
|---|---|---|
| UI | Kotlin + Jetpack Compose (Material 3) | native, no JS bridge; matches the desktop's "thin client" |
| Terminal | a VT parser (libghostty-vt via JNI, the desktop's parser) drawn on a Compose canvas | same terminal behaviour as desktop |
| Transport | SSH library with strict host-key pinning; then `hc connect` (JSON over stdin/stdout) on the machine | the core API the desktop already uses |
| Keys | Android Keystore (hardware-backed), unlocked with biometrics; passphrases never stored | brief: no plaintext secrets |
| Storage | machine list (name, target, pinned fingerprint) in app-private storage | no secrets in it |
| Background | none by default; terminals live in the remote core | battery, and nothing to keep alive |

## Ids

Reserved in M09: phone and Wear OS `applicationId` `com.optermix.app`, namespace `com.optermix`,
App Links on `optermix.app` (or `.com`) and the `optermix://` scheme. They become permanent at the
first Play upload; see [RESERVED-IDS.md](RESERVED-IDS.md) for the full list and what the person
must do first.

## Security rules (carried from the desktop)

1. First connection shows the host-key fingerprint; the person accepts it; afterwards a change is
   refused with a clear message (never auto-accepted).
2. Installing or updating a remote core only when the person taps it, with the release's signature
   and checksum verified first.
3. Deep links may open a machine the person already has; they can never add a host, key or command.
4. No telemetry, no relay server.

## Milestones

A1 read-only client (machines, spaces, terminal view) → A2 input, tabs, agents' status → A3 files
and editor → A4 Git changes. Each needs an emulator or device the person provides.
