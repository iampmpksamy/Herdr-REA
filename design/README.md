# Design

| Path | What it is |
|---|---|
| `uiux-v1/` | Source of the UI/UX v1 design canvas: 7 pages and 34 screens (ecosystem, Windows desktop, Linux app, web Hub, tablet, mobile, admin). Each screen is a `.dc.html` board; `canvas.json` holds the layout. The live canvas is a private claude.ai artifact: https://claude.ai/artifact/CQXJ2dntKcddpWM4pgdyks |
| `herdr-rea-uiux-v1.figcraft` | FigCraft version of the UI/UX v1 canvas: 7 pages, 34 boards, 132 prototype links. Open with `figcraft design/herdr-rea-uiux-v1.figcraft`. |
| `figcraft-uiux-v1/` | Converter that rebuilt the FigCraft file from the canvas: renders each board in headless Chromium (`extract.mjs`), emits FigCraft commands (`emit.py`), runs and scores them (`build.sh`, `score.py`; mean 1.51% pixels off). `previews/` holds the exported PNGs. |
| `herdr-rea-ui.figcraft`, `build-figcraft.py` | The earlier hand-built FigCraft file (7 screens) and its generator. |
| `herdr-rea-architecture.pdf` / `.html` | How Herdr REA works: functional layout, wiring and flow diagrams, the full stack (18 pages). |

Notes:
- The admin user-management and invitation screens are design only. The M08 Hub is single-owner.
- FigCraft has no Inter Medium or JetBrains Mono, so the FigCraft file uses Inter SemiBold and Liberation Mono.
- To regenerate the FigCraft file after canvas changes: `bash design/figcraft-uiux-v1/build.sh` (needs `figcraft-cli` and `web/node_modules`).
