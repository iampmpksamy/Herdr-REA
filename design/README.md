# Design

| Path | What it is |
|---|---|
| `brand/` | The OpTermix brand (0.9.0 and later): logo, mark, wordmark and icon masters (`brand/README.md`). `scripts/m09-s6-brand-icons.py` derives every app, web, PWA and tile icon from `brand/icons`. |
| `uiux-v1/` | Source of the UI/UX v1 design canvas: 7 pages and 34 screens (ecosystem, Windows desktop, Linux app, web Hub, tablet, mobile, admin). Each screen is a `.dc.html` board; `canvas.json` holds the layout. The live canvas is a private claude.ai artifact: https://claude.ai/artifact/CQXJ2dntKcddpWM4pgdyks |
| `herdr-rea-uiux-v1.figcraft` | FigCraft version of the UI/UX v1 canvas: 7 pages, 34 boards, 132 prototype links. Open with `figcraft design/herdr-rea-uiux-v1.figcraft`. <!-- name-check: keep (file name of the 0.8.0 design record) --> |
| `figcraft-uiux-v1/` | Converter that rebuilt the FigCraft file from the canvas: renders each board in headless Chromium (`extract.mjs`), emits FigCraft commands (`emit.py`), runs and scores them (`build.sh`, `score.py`; mean 1.51% pixels off). `previews/` holds the exported PNGs. |
| `herdr-rea-ui.figcraft`, `build-figcraft.py` | The earlier hand-built FigCraft file (7 screens) and its generator. <!-- name-check: keep (file name of the 0.8.0 design record) --> |
| `herdr-rea-architecture.pdf` / `.html` | How the product works: functional layout, wiring and flow diagrams, the full stack (18 pages). <!-- name-check: keep (file name of the 0.8.0 design record) --> |

Notes:
- Everything except `brand/` is a design record of 0.8.0 and shows the product under its former
  name. The files keep their names and text, because the committed FigCraft files and the PDF are
  rendered from them; a redesign under the OpTermix brand will replace them. The colour change of
  M09 is limited to the logo slot (`--logo` #0B111A, `--logo-mark` #44E5AE); the UI is not restyled.
- The admin user-management and invitation screens are design only. The Hub is single-owner.
- FigCraft has no Inter Medium or JetBrains Mono, so the FigCraft file uses Inter SemiBold and Liberation Mono.
- To regenerate the FigCraft file after canvas changes: `bash design/figcraft-uiux-v1/build.sh` (needs `figcraft-cli` and `web/node_modules`).
