#!/usr/bin/env python3
"""HERDR REA M09 (S6, S9): derive the web, PWA, CasaOS and in-app icons from design/brand/.

Run from anywhere: python3 -I scripts/m09-s6-brand-icons.py [--check]
Writes (or with --check, only compares against):
  web/public/icons/optermix-<n>.png          "any" icons (rounded master), 72-512 px
  web/public/icons/optermix-maskable-<n>.png maskable icons: full #0B111A square, the mark scaled
                                             to 88 % so it stays inside the 80 % safe circle
  web/public/icons/apple-touch-icon.png      180 px, full square (iOS rounds it itself)
  web/public/favicon.ico                     16, 32 and 48 px from the small-size variant
  defaults/frame/welcome/rea.png             64 px in-app icon (welcome, What's new, sidebar)
  deployment/casaos/docker-compose.yml       the tile `icon` and `thumbnail` data URIs (master SVG)
Pillow only (no SVG renderer needed): the PNG masters in design/brand/icons are the sources.
"""
import io
import re
import sys
import urllib.parse
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
BRAND = ROOT / "design/brand"
ICONS = BRAND / "icons"
GROUND = (0x0B, 0x11, 0x1A, 255)
ANY_SIZES = (72, 96, 128, 144, 152, 192, 384, 512)
MASKABLE_SIZES = (192, 512)
MASK_SCALE = 0.88


def resized(src: Image.Image, n: int) -> Image.Image:
    return src.resize((n, n), Image.LANCZOS)


def png_bytes(im: Image.Image) -> bytes:
    buf = io.BytesIO()
    im.save(buf, format="PNG", optimize=True)
    return buf.getvalue()


def maskable(n: int) -> Image.Image:
    mark = Image.open(ICONS / "optermix-mark-1024.png").convert("RGBA")
    side = 1024
    canvas = Image.new("RGBA", (side, side), GROUND)
    inner = round(side * MASK_SCALE)
    small = mark.resize((inner, inner), Image.LANCZOS)
    off = (side - inner) // 2
    canvas.alpha_composite(small, (off, off))
    return resized(canvas.convert("RGB"), n)


def favicon() -> bytes:
    imgs = [Image.open(ICONS / f"optermix-icon-{n}.png").convert("RGBA") for n in (16, 32, 48)]
    buf = io.BytesIO()
    imgs[-1].save(buf, format="ICO", sizes=[(16, 16), (32, 32), (48, 48)], append_images=imgs[:-1])
    return buf.getvalue()


def svg_data_uri(path: Path) -> str:
    svg = path.read_text().strip()
    # An explicit size, as the 0.8.0 tile had: some <img> hosts size a viewBox-only SVG at 300x150.
    svg = svg.replace('<svg xmlns="http://www.w3.org/2000/svg" ', '<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" ', 1)
    return "data:image/svg+xml," + urllib.parse.quote(svg, safe="")


def compose_text(text: str) -> str:
    uri = svg_data_uri(BRAND / "optermix-icon.svg")
    out, n = re.subn(r'^(\s*(?:icon|thumbnail): )"data:image/svg\+xml,[^"]*"$', lambda m: f'{m.group(1)}"{uri}"', text, flags=re.M)
    if n != 3:
        raise SystemExit(f"docker-compose.yml: expected 3 icon/thumbnail data URIs, found {n}")
    return out


def outputs() -> dict:
    master = Image.open(ICONS / "optermix-icon-1024.png").convert("RGBA")
    files = {}
    for n in ANY_SIZES:
        files[f"web/public/icons/optermix-{n}.png"] = png_bytes(resized(master, n))
    for n in MASKABLE_SIZES:
        files[f"web/public/icons/optermix-maskable-{n}.png"] = png_bytes(maskable(n))
    files["web/public/icons/apple-touch-icon.png"] = (ICONS / "optermix-icon-square-180.png").read_bytes()
    files["web/public/favicon.ico"] = favicon()
    files["defaults/frame/welcome/rea.png"] = (ICONS / "optermix-icon-64.png").read_bytes()
    compose = ROOT / "deployment/casaos/docker-compose.yml"
    files["deployment/casaos/docker-compose.yml"] = compose_text(compose.read_text()).encode()
    return files


def main() -> int:
    check = "--check" in sys.argv[1:]
    stale = []
    for rel, data in outputs().items():
        path = ROOT / rel
        if path.exists() and path.read_bytes() == data:
            continue
        stale.append(rel)
        if not check:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
    verb = "stale" if check else "written"
    print(f"m09-s6-brand-icons: {len(stale)} {verb}" + "".join(f"\n  {s}" for s in stale))
    return 1 if check and stale else 0


if __name__ == "__main__":
    sys.exit(main())
