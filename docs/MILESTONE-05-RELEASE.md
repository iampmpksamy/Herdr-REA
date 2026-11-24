# Milestone 05 release: Herdr REA 0.5.0

Built locally 2026-11-24 from `feature/m05-reliability` (herdr-app base `2d1464e` + Herdr REA changes). Not installed
on this PC and not published (pushing and the GitHub release wait for the person).

| Artifact | SHA-256 |
|---|---|
| `dist/HerdrREA-0.5.0-x64.msi` (per-user installer, unsigned) | `00c3953db31122dab2ac5ddc620e69d5b8cc1f7a6302881208783d133d69f26c` |
| `dist/HerdrREA-0.5.0-x64.zip` (portable) | `93b87ed3266b6dd6f729c499614bcede1d935dee392a7b8413bdc0bd19cf598c` |
| `herdr-rea.exe` inside both | `ce3365465f7ffcf97c35fbbde82fa32c7c423addaabd16ade7b45f014f15c53c` |
| bundled herdr-core 0.1.22 | `9ad0b288251befa6ec6000fbc27e46073af5f9f19717be3bf762e9b876070f7b` (unchanged) |
| `dist/SHA256SUMS.txt`, `dist/build-manifest.json` | list every file above; the manifest records herdr-app `2d1464e` |

`herdr-rea.exe --version` → `herdr-app 0.5.0 (Herdr REA)`.

## Release notes

[../CHANGELOG.md](../CHANGELOG.md) `0.5.0`: the lost-program report, the upstream herdr-app changes for mods, and fixes
for the OpenCode version check and control commands on a closed pipe. Tests:
[MILESTONE-05-TEST-REPORT.md](MILESTONE-05-TEST-REPORT.md).

## Publish checklist (for the person)

1. Push `feature/m05-reliability`; fast-forward `main` and push it; tag `v0.5.0`.
2. `gh release create v0.5.0` with the MSI, zip and `SHA256SUMS.txt` from `dist/`.
3. Install the MSI over 0.4.0; Settings → Agents should show OpenCode as installed with its version.
