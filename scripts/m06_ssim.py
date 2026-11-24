#!/usr/bin/env python3
"""HERDR REA M06: block SSIM (8x8 windows, grayscale) between two same-size screenshots.
No numpy needed; pixels come from ImageMagick. Prints full-resolution SSIM, a quarter-
resolution SSIM (layout/structure, glyph weight blurred away) and SSIM per named region.

    python3 scripts/m06_ssim.py reference.png candidate.png [name:x,y,w,h ...]
"""
import subprocess
import sys


def gray(path, scale=None):
    args = ['convert', path] + (['-resize', scale] if scale else []) + ['-colorspace', 'Gray', '-depth', '8']
    size = subprocess.check_output(args + ['-format', '%w %h', 'info:'], text=True).split()
    w, h = int(size[0]), int(size[1])
    data = subprocess.check_output(args + ['gray:-'])
    return w, h, data


def ssim(a, b, w, h, box=None, n=8):
    x0, y0, bw, bh = box or (0, 0, w, h)
    c1, c2 = (0.01 * 255) ** 2, (0.03 * 255) ** 2
    total, count = 0.0, 0
    for by in range(y0, y0 + bh - n + 1, n):
        for bx in range(x0, x0 + bw - n + 1, n):
            xs = [a[(by + j) * w + bx + i] for j in range(n) for i in range(n)]
            ys = [b[(by + j) * w + bx + i] for j in range(n) for i in range(n)]
            k = len(xs)
            mx, my = sum(xs) / k, sum(ys) / k
            vx = sum((v - mx) ** 2 for v in xs) / k
            vy = sum((v - my) ** 2 for v in ys) / k
            cov = sum((p - mx) * (q - my) for p, q in zip(xs, ys)) / k
            total += ((2 * mx * my + c1) * (2 * cov + c2)) / ((mx * mx + my * my + c1) * (vx + vy + c2))
            count += 1
    return total / count


def main():
    ref, cand = sys.argv[1], sys.argv[2]
    w, h, a = gray(ref)
    w2, h2, b = gray(cand)
    if (w, h) != (w2, h2):
        sys.exit(f'sizes differ: {w}x{h} vs {w2}x{h2}')
    print(f'full-resolution SSIM: {ssim(a, b, w, h):.4f}')
    qw, qh, qa = gray(ref, '25%')
    _, _, qb = gray(cand, '25%')
    print(f'quarter-resolution (layout) SSIM: {ssim(qa, qb, qw, qh, n=4):.4f}')
    for spec in sys.argv[3:]:
        name, box = spec.split(':')
        print(f'  {name}: {ssim(a, b, w, h, tuple(int(v) for v in box.split(","))):.4f}')


if __name__ == '__main__':
    main()
