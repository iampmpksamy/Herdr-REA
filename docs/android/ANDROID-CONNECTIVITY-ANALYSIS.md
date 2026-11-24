# Android connectivity analysis

Static only (dynamic and network observation: BLOCKED / not done by rule).

## Observed

- `INTERNET` and `ACCESS_NETWORK_STATE` permissions; no cleartext or relay service component.
- An Expo native module `dev.herdr.ssh.ExpoHerdrSshModule` with `SshConnectionConfig`, `SshEndpoint`
  and `ActiveConnection`: the phone opens **SSH connections itself**.
- An SSH library with SFTP support among 511 "ssh" classes (sshj).
- `PinningVerifier`: a custom host-key verifier.
- `MinisignVerifier` and a `checksum` step next to `installUnixBridge` / `installWindowsBridge`.

## Inferred architecture

```
phone (React Native UI)
   │  JS ⇄ Expo module (Kotlin)
   ▼
SSH (sshj) ──► remote machine ──► herdr-core ("bridge") ──► terminals / agents
               (host key pinned)   installed on demand, download verified with minisign + checksum
```

This matches the desktop design: the client is thin, herdr-core on each machine owns the
terminals, and they keep running when the phone disconnects.

## What Herdr REA takes from this (design only)

| Practice | Herdr REA |
|---|---|
| Host keys pinned; never silently accepted | desktop relies on OpenSSH `known_hosts` with strict checking (herdr-core); a future Android client must pin per machine and show the fingerprint on first use |
| Remote installs verified (signature + checksum) before running | Herdr REA never installs on a remote machine by itself; `hc machine add --install` / Update only when the person clicks, and the core verifies its own downloads |
| Direct SSH, no cloud relay | same: no Herdr REA server exists |

Not analysed: the JavaScript bundle's protocol messages (would mean reading proprietary code beyond
names) and live traffic (pinning bypass and interception are forbidden by the brief).
