#!/usr/bin/env python3
"""Sheets for the see-through joins (see seams-ab.sh): each row is a kind of join, Electron's picture, native before and native after, in
the dark and the light page, a crop of each at 6 times.

  seams-ab.py <work dir> <out dir>
"""
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

work, out = Path(sys.argv[1]), Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)
FONT = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"
KINDS = [("amounts", "different amounts"), ("triangles", "boxes overlap"), ("fades", "see-through gradients")]


def font(n):
    try:
        return ImageFont.truetype(FONT, n)
    except OSError:
        return ImageFont.load_default()


def sheet(rows, cols, theme, cell, note):
    bg, fg = ((20, 21, 28), (232, 234, 242)) if theme == "dark" else ((246, 246, 250), (29, 27, 38))
    pad, head, side = 14, 58, 190
    w = side + len(cols) * (cell[0] + pad) + pad
    h = head + len(rows) * (cell[1] + pad) + pad
    im = Image.new("RGB", (w, h), bg)
    d = ImageDraw.Draw(im)
    d.text((pad, 12), note, fill=fg, font=font(13))
    for i, c in enumerate(cols):
        d.text((side + i * (cell[0] + pad), head - 22), c, fill=fg, font=font(15))
    for r, (label, imgs) in enumerate(rows):
        y = head + r * (cell[1] + pad)
        d.text((pad, y + cell[1] // 2 - 8), label, fill=fg, font=font(14))
        for i, img in enumerate(imgs):
            im.paste(img.resize(cell, Image.NEAREST).convert("RGB"), (side + i * (cell[0] + pad), y))
    return im


for theme in ("dark", "light"):
    rows = []
    for kind, label in KINDS:
        n = f"{kind}-{theme}"
        crop = (4, 4, 52, 44)  # 48 x 40 pixels of the page
        imgs = [Image.open(work / "seams" / d / f"{n}.png").convert("RGBA").crop(crop) for d in ("electron", "before", "after")]
        rows.append((label, imgs))
    sheet(rows, ["Electron (today)", "Native, before", "Native, after"], theme, (288, 240), "Where see-through shapes meet: the page showing through the joins (6x). Electron and native before show light lines; after closes them.").save(out / f"seams-seethrough-{theme}.png")
print("sheets in", out)
