# Milestone 04 release: Herdr REA 0.4.0

Built locally 2026-11-24 from `feature/m04-coding-agents`. Not installed on this PC and not published
(pushing and the GitHub release wait for the person).

| Artifact | SHA-256 |
|---|---|
| `dist/HerdrREA-0.4.0-x64.msi` (per-user installer, unsigned) | `055ea597950ffd9f72fcd57caeec2a41e843edea8e216042e4cb32d5b67e4f09` |
| `dist/HerdrREA-0.4.0-x64.zip` (portable) | `c3f8df7c490b3b39c0c709f3abcc87b446cfce5029bbe3f7a6ffb755423f90dd` |
| `herdr-rea.exe` inside both | `7e866e75d614106f85cc4ee2c84e88b9e43567172438710cd8d795ae4af0222e` |
| bundled herdr-core 0.1.22 | `9ad0b288251befa6ec6000fbc27e46073af5f9f19717be3bf762e9b876070f7b` (unchanged since 0.3.0) |
| `dist/SHA256SUMS.txt`, `dist/build-manifest.json` | list every file above |

`herdr-rea.exe --version` → `herdr-app 0.4.0 (Herdr REA)`.

## Release notes

See [../CHANGELOG.md](../CHANGELOG.md) `0.4.0`: the Delegate dialog, "No status" for agents that don't
report, Settings → Agents telling broken agent commands apart, and the fix for starting OpenCode and
Antigravity with a first message. Tests: [MILESTONE-04-TEST-REPORT.md](MILESTONE-04-TEST-REPORT.md).

## Publish checklist (for the person)

1. `git push -u origin feature/m04-coding-agents`; fast-forward `main` and push it; tag `v0.4.0`.
2. `gh release create v0.4.0` with the MSI, zip and `SHA256SUMS.txt` from `dist/`.
3. Install the MSI over 0.3.0 and open Settings → Agents and the Agents panel once.
