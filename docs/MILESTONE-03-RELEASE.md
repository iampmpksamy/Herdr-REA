# Milestone 03 release: Herdr REA 0.3.0

Built locally 2026-11-24 from `feature/m03-ssh-multi-machine`. **Not published** (pushing and
publishing need the person; see [GITHUB-WORKFLOW.md](GITHUB-WORKFLOW.md)).

| Artifact | SHA-256 |
|---|---|
| `dist/HerdrREA-0.3.0-x64.msi` (per-user installer, unsigned) | `16e5ccd8cb4938d4eca78ba2441d906a588d705b9903b9e345eea4eb216b324e` |
| `dist/HerdrREA-0.3.0-x64.zip` (portable) | `2803cac3cce833e6be8719c87605f9bb0828fb373692d5b7eebbee4d12747d24` |
| `herdr-rea.exe` inside both | `05eae64f9ce1c5e0998e5dde70d4e8b755cce26146df0ee8a3661ab457ff2f65` |
| bundled herdr-core 0.1.22 | `9ad0b288251befa6ec6000fbc27e46073af5f9f19717be3bf762e9b876070f7b` (zip `37cae9d6…`) |
| `dist/SHA256SUMS.txt`, `dist/build-manifest.json` | list every file above |

Installed: this PC was upgraded in place from 0.2.0 (msiexec exit 0, one product registered).

## Release notes

See [../CHANGELOG.md](../CHANGELOG.md) `0.3.0`: remote editing and saving with conflict protection,
remote file operations with trash, remote Git and search, machine diagnostics, a manual GitHub
release check, and a fix for `--version`/`--help` crashing on a closed pipe.

## Publish checklist (for the person)

1. `git push -u origin main` and `git push -u origin feature/m03-ssh-multi-machine`; open and merge the PR.
2. Either run the **release-windows** workflow (version `0.3.0`) and publish its draft, or create a
   release `v0.3.0` by hand and attach the MSI, zip and `SHA256SUMS.txt` from `dist/`.
3. Settings → Updates → Check GitHub on any older install should then show v0.3.0.
