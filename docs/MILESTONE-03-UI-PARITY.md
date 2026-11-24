# Milestone 03 UI parity

## Method

Native-vs-native comparison against the person's screenshots of the official Herdr Windows app,
as in [UI-UX-PARITY-REPORT.md](UI-UX-PARITY-REPORT.md). The Craft Anything project's automatic
"website" check compares with the GitHub page of herdr-app; it is **NOT_APPLICABLE** to this desktop
app and was not used for refinement.

## What changed visually in 0.3.0

| Surface | Change | Reference counterpart |
|---|---|---|
| Editor header (remote file) | Save button and `· <machine>` instead of "read-only" | none (editor is a Herdr REA feature) |
| Settings → Machines | Diagnose button per connected machine; diagnostics card with Copy report / Close | reference row has Update / Rename / Remove only — layout and styles reused (`this.button`, raised card) |
| Settings → Updates | "Herdr REA releases" section with Check GitHub | reference has app/core rows only |
| Files delete dialog (remote) | "Move to trash" wording | none |

No layout, sidebar, tab bar, palette or terminal code changed, so the M02 measurements stand:
remote space 99.5 % / 97.5 %, palette 99.3 % / 97.7 %, Files 97.8 % / 91.1 %, Changes 95.9 % / 86.6 %
(layout / perceptual). New states have no reference screenshot to compare with; their screenshots
are in `docs/evidence/m03/` (local).
