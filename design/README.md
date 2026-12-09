# Design

| Path | What it is |
|---|---|
| `brand/` | The OpTermix brand (0.9.0 and later): logo, mark, wordmark and icon masters (`brand/README.md`). `scripts/m09-s6-brand-icons.py` derives every app, web, PWA and tile icon from `brand/icons`. |
| `uiux-v1/` | Source of the design canvas **OpTermix - UI/UX v1**: 7 pages and 34 screens (ecosystem, Windows app, Linux app, web app, tablet app, mobile app, admin). Each screen is a `.dc.html` board; `canvas.json` holds the layout. Renamed from the 0.8.0 canvas and compared screen by screen with the code on 2026-12-09 (desktop and Hub 0.9.1, Android app 0.10.0): the Windows, Linux, web, tablet and mobile pages show what the code shows; the tablet and mobile pages show the native Android app. The live canvas is a private claude.ai artifact: https://claude.ai/artifact/CQXJ2dntKcddpWM4pgdyks |
| `herdr-rea-uiux-v1.figcraft` | FigCraft version of the UI/UX v1 canvas: 7 pages, 34 boards, 132 prototype links. Open with `figcraft design/herdr-rea-uiux-v1.figcraft`. <!-- name-check: keep (file name of the 0.8.0 design record) --> |
| `figcraft-uiux-v1/` | Converter that rebuilt the FigCraft file from the canvas: renders each board in headless Chromium (`extract.mjs`), emits FigCraft commands (`emit.py`), runs and scores them (`build.sh`, `score.py`; mean 1.51% pixels off). `previews/` holds the exported PNGs. |
| `herdr-rea-ui.figcraft`, `build-figcraft.py` | The earlier hand-built FigCraft file (7 screens) and its generator. <!-- name-check: keep (file name of the 0.8.0 design record) --> |
| `herdr-rea-architecture.pdf` / `.html` | How the product works: functional layout, wiring and flow diagrams, the full stack (18 pages). <!-- name-check: keep (file name of the 0.8.0 design record) --> |

Notes:
- `uiux-v1/` is the OpTermix canvas (above). The FigCraft files, the converter's previews and the
  architecture PDF are still the design record of 0.8.0 and show the product under its former
  name: they were rendered from the 0.8.0 canvas and were **not** regenerated from the new one.
  The desktop and web UI keep the graphite and teal colours; the logo slot is `--logo` #0B111A
  with `--logo-mark` #44E5AE; the Android app uses the brand colours for its whole UI.
- `uiux-v1/GUIDE.md` is the brief the 0.8.0 canvas was drawn from; its notes on the admin
  navigation, the phone's bottom tabs and the device list no longer describe the canvas.
- The admin user-management and invitation screens are design only. The Hub is single-owner.
- FigCraft has no Inter Medium or JetBrains Mono, so the FigCraft file uses Inter SemiBold and Liberation Mono.
- To regenerate the FigCraft file after canvas changes: `bash design/figcraft-uiux-v1/build.sh` (needs `figcraft-cli` and `web/node_modules`).
