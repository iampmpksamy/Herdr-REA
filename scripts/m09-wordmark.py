#!/usr/bin/env python3
"""OpTermix wordmark SVGs (M09): the owner's logo (design/brand/optermix-logo-wordmark.png) redrawn
as vectors. Text is converted to outlines, so the SVGs need no font.

Font: Montserrat (SIL Open Font License 1.1, https://github.com/JulietaUla/Montserrat), Bold for
the name and SemiBold for the tagline. The font files are not in the repository; pass their folder:

  python3 -m venv /tmp/wm && /tmp/wm/bin/pip install fonttools==4.55.3 uharfbuzz==0.45.0
  /tmp/wm/bin/python scripts/m09-wordmark.py <folder with Montserrat-Bold.ttf and Montserrat-SemiBold.ttf>

Writes design/brand/optermix-wordmark.svg (for dark backgrounds), optermix-wordmark-light.svg
(for light backgrounds) and optermix-logo.svg (mark, name and tagline on #0B111A).
"""
import sys
from pathlib import Path

import uharfbuzz as hb
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

GREEN, INK, WHITE = "#44E5AE", "#0B111A", "#FFFFFF"
ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "design" / "brand"


class Face:
    def __init__(self, path):
        self.tt = TTFont(path)
        self.glyphs = self.tt.getGlyphSet()
        self.upem = self.tt["head"].unitsPerEm
        blob = hb.Blob.from_file_path(str(path))
        self.font = hb.Font(hb.Face(blob))
        self.order = self.tt.getGlyphOrder()

    def shape(self, text):
        buf = hb.Buffer()
        buf.add_str(text)
        buf.guess_segment_properties()
        hb.shape(self.font, buf, {"kern": True, "liga": False})
        return list(zip(buf.glyph_infos, buf.glyph_positions))

    def run(self, text, size, x, baseline, colors):
        """Paths for `text` at `size` px, left edge x, baseline y; colors(i) gives the fill of char i."""
        s = size / self.upem
        out, pen_x = [], 0.0
        for info, pos in self.shape(text):
            name = self.order[info.codepoint]
            pen = SVGPathPen(self.glyphs)
            # font units (y up) -> SVG (y down)
            self.glyphs[name].draw(TransformPen(pen, (s, 0, 0, -s, x + (pen_x + pos.x_offset) * s, baseline)))
            d = pen.getCommands()
            if d:
                out.append((colors(info.cluster), d))
            pen_x += pos.x_advance
        return out, pen_x * s

    def width(self, text, size):
        return sum(p.x_advance for _, p in self.shape(text)) * size / self.upem

    def cap(self, size):
        return self.tt["OS/2"].sCapHeight * size / self.upem


def paths_svg(paths):
    by = {}
    for color, d in paths:
        by.setdefault(color, []).append(d)
    return "".join(f'<path fill="{c}" d="{" ".join(ds)}"/>' for c, ds in by.items())


def fmt(svg):
    # round coordinates to 2 decimals to keep the files small
    import re
    return re.sub(r"-?\d+\.\d{3,}", lambda m: f"{float(m.group()):.2f}".rstrip("0").rstrip("."), svg)


def main():
    fonts = Path(sys.argv[1])
    semi, medium = Face(fonts / "Montserrat-Bold.ttf"), Face(fonts / "Montserrat-SemiBold.ttf")
    name = "OpTermix"
    last = len(name) - 1  # the green "x"

    # Wordmark alone: 160 px type, tight box.
    size, pad = 160, 8
    cap = semi.cap(size)
    asc = semi.tt["hhea"].ascent * size / semi.upem
    desc = -semi.tt["OS/2"].sTypoDescender * size / semi.upem
    w = semi.width(name, size)
    base = pad + asc
    H = base + desc + pad
    for fname, fg in (("optermix-wordmark.svg", WHITE), ("optermix-wordmark-light.svg", INK)):
        paths, _ = semi.run(name, size, pad, base, lambda i, fg=fg: GREEN if i == last else fg)
        svg = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w + 2 * pad:.0f} {H:.0f}" role="img">'
               f'<title>OpTermix</title>{paths_svg(paths)}</svg>\n')
        (OUT / fname).write_text(fmt(svg))

    # Full logo, laid out like the owner's PNG (1448 x 1086): mark, name, tagline on #0B111A.
    W, Hh = 1448, 1086
    mark = ('<g fill="none" stroke="#44E5AE" stroke-width="16" stroke-linecap="round" stroke-linejoin="round">'
            '<rect x="566" y="234" width="316" height="258" rx="56"/><path d="M624 304 L684 364 L624 424"/>'
            '<path d="M714 420 H816"/></g><circle cx="822" cy="282" r="15" fill="#44E5AE"/>')
    nsize = 190
    nw = semi.width(name, nsize)
    npaths, _ = semi.run(name, nsize, (W - nw) / 2, 700, lambda i: GREEN if i == last else WHITE)
    tag = "One Terminal. Infinite Agents. Anywhere."
    tsize = 56
    tw = medium.width(tag, tsize)
    tpaths, _ = medium.run(tag, tsize, (W - tw) / 2, 802, lambda i: GREEN)
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {Hh}" role="img">'
           f'<title>OpTermix: One Terminal. Infinite Agents. Anywhere.</title>'
           f'<rect width="{W}" height="{Hh}" fill="{INK}"/>{mark}{paths_svg(npaths)}{paths_svg(tpaths)}</svg>\n')
    (OUT / "optermix-logo.svg").write_text(fmt(svg))
    print("wrote", *(OUT / f for f in ("optermix-wordmark.svg", "optermix-wordmark-light.svg", "optermix-logo.svg")))


if __name__ == "__main__":
    main()
