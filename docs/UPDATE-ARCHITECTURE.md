# Update architecture

Herdr REA is independent of Herdr's release servers.

| Part | Behaviour |
|---|---|
| Automatic app updates | **none**. `src/update.rs` checks only when `HERDR_RELEASES_URL` is set (never by default); Herdr's `releases.herdr.dev` is never contacted |
| Automatic core updates | none; the bundled herdr-core 0.1.22 ships inside the MSI |
| Settings → Updates → **Check GitHub** (M03) | only when pressed: `GET https://api.github.com/repos/iampmpksamy/Herdr-REA/releases?per_page=20`; drafts and pre-releases ignored; highest `vX.Y.Z` compared with this version |
| Results | not checked · repository not published · **No release published yet** · `vX` is published (Open release page) · up to date · rate limited · error |
| Open release page | opens only URLs under `https://github.com/iampmpksamy/Herdr-REA/releases` in the browser |
| Install | the person downloads the MSI, compares its SHA-256 with `SHA256SUMS.txt`, runs it; the MSI upgrades in place (same UpgradeCode) |

Nothing is downloaded or executed by the app. No token is used; unauthenticated API limits apply
(60 requests/hour per IP).

Verified: with the repository public and no releases, the check shows "No release published yet"
(live, 2026-11-24).
