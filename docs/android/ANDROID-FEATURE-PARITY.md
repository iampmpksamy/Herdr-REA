# Android feature parity (reference mobile app vs Herdr REA)

Herdr REA has **no Android app yet**. This table records what the reference app appears to offer
(static evidence) and where Herdr REA stands on the desktop, so a future client has a target.

| Feature | Reference mobile (inferred from static evidence) | Herdr REA desktop 0.3.0 | Herdr REA Android |
|---|---|---|---|
| SSH machines | yes (`SshConnectionConfig`) | yes (herdr-core `hc machine`) | planned |
| Host-key pinning | yes (`PinningVerifier`) | yes (OpenSSH strict, via core) | planned |
| Install core on a machine | yes, Unix and Windows (`install*Bridge`) | person-initiated only | planned, person-initiated |
| Verified downloads | yes (`MinisignVerifier`, checksum) | core verifies its own | planned |
| Terminals that survive disconnect | yes (core) | yes (core) | planned |
| Spaces / tabs | likely (same core layout document) | yes | planned |
| Files browse / edit | SFTP classes present | yes, local + remote (M03) | planned |
| Git changes | unknown | yes, local + remote (M03) | later |
| Image attach | yes (picker, cropper) | paste/drop images into terminals | planned |
| Voice input | permission present | no | later |
| Biometric key unlock | permission present | n/a | planned |
| Paid license check | yes (Play / PairIP) | none | none |

Unknowns (need a dynamic run the person approves): which screens exist, whether it edits files,
how it shows agents' status, offline behaviour.
