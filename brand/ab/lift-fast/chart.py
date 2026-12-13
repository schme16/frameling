#!/usr/bin/env python3
"""chart.py SUMMARY.json OUT.png: before/after bars of the pen lift (plain line) and the live picture cost at 4,000-5,000 points
(plain, mirror both ways, stamp tip). Bars are medians of the runs; dots are the single runs."""
import json, sys, statistics as st
from PIL import Image, ImageDraw, ImageFont

d = json.load(open(sys.argv[1]))
def runs(sc, tag):
    return [r for _, r in d.get(f"{sc}/{tag}", [])]
F = lambda n: ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", n)
W, H = 1500, 760
im = Image.new("RGB", (W, H), "#ffffff"); g = ImageDraw.Draw(im)
BEFORE, AFTER, INK, GRID = "#8a8f98", "#2f6fdd", "#1b1f27", "#e3e6eb"
g.text((40, 22), "Pen lift and live picture, before and after (GTX 1080, Xvfb, 1400x900 window, 5,000 point scribble), in ms", font=F(22), fill=INK)

def panel(x0, y0, w, h, title, groups, ymax, unit="ms"):
    """groups: [(label, [(series, [values])])] ; each group has a before and an after bar."""
    g.text((x0, y0 - 34), title, font=F(18), fill=INK)
    for k in range(0, int(ymax) + 1, max(1, int(ymax // 5))):
        y = y0 + h - h * k / ymax
        g.line((x0, y, x0 + w, y), fill=GRID); g.text((x0 - 34, y - 8), str(k), font=F(12), fill=INK)
    gw = w / len(groups)
    for i, (label, series) in enumerate(groups):
        cx = x0 + gw * i + gw / 2
        g.text((cx - len(label) * 4, y0 + h + 8), label, font=F(14), fill=INK)
        for j, (name, vals) in enumerate(series):
            if not vals: continue
            m = st.median(vals); bx = cx + (j - 1) * 62 + 4
            col = BEFORE if name == "before" else AFTER
            g.rectangle((bx, y0 + h - h * m / ymax, bx + 54, y0 + h), fill=col)
            g.text((bx + 4, y0 + h - h * m / ymax - 20), f"{m:.1f}", font=F(14), fill=INK)
            for v in vals:
                yy = y0 + h - h * min(v, ymax) / ymax
                g.ellipse((bx + 22, yy - 3, bx + 32, yy + 7), outline=INK, fill="#ffffff")
            g.text((bx + 2, y0 + h + 28 + 0), name, font=F(11), fill=INK)

def sub(tag, sc, key):
    return [r[key] for r in runs(sc, tag) if r.get(key) is not None]
def live(tag, sc):
    out = []
    for r in runs(sc, tag):
        v = r["live"].get("4") or r["live"].get(4)
        if v is not None: out.append(v)
    return out

lift = lambda tag: [r["lift"] for r in runs("plain", tag)]
page = lambda tag: sub(tag, "plain", "page")
doc = lambda tag: sub(tag, "plain", "doc")
panel(70, 120, 470, 520, "Pen lift, plain line (the frame the stroke settles in)", [
    ("whole lift", [("before", lift("base")), ("after", lift("after"))]),
    ("redraw page", [("before", page("base")), ("after", page("after"))]),
    ("put in doc", [("before", doc("base")), ("after", doc("after"))]),
], 16)
panel(640, 120, 380, 520, "Live picture per frame, 4-5k points", [
    ("plain line", [("before", live("base", "plain")), ("after", live("after", "plain"))]),
    ("mirror, both ways", [("before", live("base", "mirror")), ("after", live("after", "mirror"))]),
], 50)
panel(1130, 120, 330, 520, "Same, stamp tip (not changed)", [
    ("stamp tip", [("before", live("base", "tip")), ("after", live("after", "tip"))]),
], 130)
g.text((40, H - 40), "Grey is before (commit 4c491c53), blue is after. Bars are the median of the runs, circles are each run. Lower is better.", font=F(14), fill=INK)
im.save(sys.argv[2])
