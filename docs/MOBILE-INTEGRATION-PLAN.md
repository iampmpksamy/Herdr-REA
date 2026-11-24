# Mobile integration plan

How a future Herdr REA Android client and the Windows app work together. Design:
[android/FUTURE-ANDROID-ARCHITECTURE.md](android/FUTURE-ANDROID-ARCHITECTURE.md). Reference
analysis: [android/ANDROID-XAPK-AUDIT.md](android/ANDROID-XAPK-AUDIT.md).

1. **Shared state through the machines, not through a server.** Spaces of a machine live in that
   machine's core document, so the phone and the PC show the same spaces and the same live
   terminals when both connect to it. No Herdr REA cloud service is introduced.
2. **The PC as a machine.** For the phone to reach this Windows PC's local spaces, the PC must be
   reachable over SSH (Windows OpenSSH Server, a person's decision) with herdr-core on it. Herdr REA
   will not enable an SSH server by itself.
3. **Pairing.** The phone adds machines by ssh target; the first connection shows the host-key
   fingerprint, which the person can compare with Settings → Machines → Diagnose on the PC side
   (a fingerprint line is a planned addition).
4. **Keys.** Each device keeps its own key; the person adds the phone's public key to the server's
   `authorized_keys`. No key is copied between devices by Herdr REA.
5. **Compatibility.** The phone uses the same core methods listed in
   [CROSS-PLATFORM-PROTOCOL.md](CROSS-PLATFORM-PROTOCOL.md) and shows Update when a core is too old.

Blocked now: building or testing any Android code (no SDK/emulator/device).
