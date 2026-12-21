#!/usr/bin/env python3
"""chart.py SUMMARY.json OUT.png: before and after for the bristle line (what one live picture costs as the line grows, log scale) and for the pen
lift on stamp lines (the frame that settles the line into the page), with a table of frame times. Reads summary.json from analyze.py."""
import json, sys, math, statistics as st
from PIL import Image, ImageDraw, ImageFont

d = json.load(open(sys.argv[1]))
F = lambda n: ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", n)
FB = lambda n: ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", n)
INK, GRID, BEFORE, AFTER = "#1b1f27", "#e3e6eb", "#8a8f98", "#2f6fdd"
W, H = 1600, 1250
im = Image.new("RGB", (W, H), "#ffffff"); g = ImageDraw.Draw(im)
g.text((40, 24), "Bristle lines and the pen lift on stamp lines, before and after", font=FB(24), fill=INK)
g.text((40, 58), "GTX 1080, Xvfb, 1400x900 window, a 5,000 point scribble, release builds, each run alone under the timing lock, alternated before and after. Thin lines are single runs, thick the median.", font=F(15), fill=INK)

def runs(sc, tag):
    return [r for _, r in d.get(f"{sc}/{tag}", [])]

def series(sc, tag):
    return [{int(k): v for k, v in r["live"].items()} for r in runs(sc, tag)]

def med(sc, tag, k):
    v = [r[k] for r in runs(sc, tag) if r.get(k) is not None]
    return st.median(v) if v else None

def panel(x0, y0, w, h, title, sub, sc, lo, hi, log):
    g.text((x0, y0 - 56), title, font=FB(18), fill=INK)
    g.text((x0, y0 - 30), sub, font=F(13), fill=INK)
    xs = [0, 1, 2, 3, 4]
    px = lambda k: x0 + w * k / 4
    f = (lambda v: math.log10(max(v, lo))) if log else (lambda v: v)
    py = lambda v: y0 + h - h * (f(min(v, hi)) - f(lo)) / (f(hi) - f(lo))
    ticks = [lo * 10 ** i for i in range(int(math.log10(hi / lo)) + 1)] if log else [hi * i / 5 for i in range(6)]
    for t in ticks:
        g.line((x0, py(t), x0 + w, py(t)), fill=GRID); g.text((x0 - 46, py(t) - 8), f"{t:g}", font=F(12), fill=INK)
    for k in xs:
        g.text((px(k) - 10, y0 + h + 6), f"{k}k", font=F(12), fill=INK)
    g.text((x0 + w / 2 - 60, y0 + h + 26), "points drawn so far", font=F(12), fill=INK)
    g.text((x0 - 46, y0 - 16), "ms", font=F(12), fill=INK)
    for tag, col in (("before", BEFORE), ("after", AFTER)):
        ss = series(sc, tag)
        for s in ss:
            pts = [(px(k), py(s[k])) for k in xs if k in s]
            if len(pts) > 1: g.line(pts, fill=col, width=1)
        meds = [(k, st.median([s[k] for s in ss if k in s])) for k in xs if any(k in s for s in ss)]
        if len(meds) > 1: g.line([(px(k), py(v)) for k, v in meds], fill=col, width=4)
        if meds:
            k, v = meds[-1]
            g.text((px(k) - 120, py(v) + (-26 if tag == "after" else 10)), f"{tag} {v:.1f} ms", font=FB(14), fill=col)
    g.rectangle((x0 + 12, y0 + 8, x0 + 28, y0 + 14), fill=BEFORE); g.text((x0 + 34, y0 + 2), "before", font=F(13), fill=INK)
    g.rectangle((x0 + 100, y0 + 8, x0 + 116, y0 + 14), fill=AFTER); g.text((x0 + 122, y0 + 2), "after", font=F(13), fill=INK)

panel(80, 150, 640, 330, "Bristle brush (14 hairs, size 8): one live picture", "log scale; a 5,000 point line is about 65,000 px long", "bristle", 0.5, 5000, True)

def bars(x0, y0, w, h, title, sub, key, scs, labels, hi):
    g.text((x0, y0 - 56), title, font=FB(18), fill=INK)
    g.text((x0, y0 - 30), sub, font=F(13), fill=INK)
    py = lambda v: y0 + h - h * min(v, hi) / hi
    for i in range(6):
        t = hi * i / 5
        g.line((x0, py(t), x0 + w, py(t)), fill=GRID); g.text((x0 - 46, py(t) - 8), f"{t:g}", font=F(12), fill=INK)
    gw = w / len(scs)
    for i, (sc, lab) in enumerate(zip(scs, labels)):
        for j, (tag, col) in enumerate((("before", BEFORE), ("after", AFTER))):
            v = med(sc, tag, key)
            if v is None: continue
            bx = x0 + gw * i + gw * 0.15 + j * gw * 0.35
            g.rectangle((bx, py(v), bx + gw * 0.3, y0 + h), fill=col)
            g.text((bx, py(v) - 18), f"{v:.0f}", font=FB(14), fill=col)
        g.text((x0 + gw * i + 10, y0 + h + 8), lab, font=F(13), fill=INK)

bars(860, 150, 640, 330, "Pen lift on a stamp line (ms): not improved", "tried seeding the page caches at the lift, it was slower, so it is out (see state.md); before grey, after blue", "lift", ["stamp", "stamp3"], ["default stamp", "stamp, spacing 3"], 100)

y0 = 600
g.text((80, y0), "Frames while the 5,000 point line was drawn (medians of the runs)", font=FB(18), fill=INK)
cols = [("", 330), ("runs", 60), ("median frame ms", 160), ("95th pct ms", 120), ("longest ms", 110), ("frames over 20 ms", 170), ("pen to card ms", 140), ("lift ms", 90), ("live picture ms at 4k", 170)]
x = 80
for name, w in cols:
    g.text((x, y0 + 36), name, font=FB(13), fill=INK); x += w
g.line((80, y0 + 58, 1560, y0 + 58), fill=INK)
label = {"bristle": "bristle brush", "stamp": "default stamp", "stamp3": "stamp, spacing 3"}
y = y0 + 66
for sc in ("bristle", "stamp", "stamp3"):
    for tag in ("before", "after"):
        rs = runs(sc, tag)
        if not rs: continue
        over = [r["over20"] / r["frames"] * 100 for r in rs if r.get("frames")]
        live4 = [r["live"].get("4") or r["live"].get(4) for r in rs]
        live4 = [v for v in live4 if v is not None]
        vals = [f"{label[sc]}, {tag}", str(len(rs)), f"{med(sc, tag, 'median'):.1f}", f"{med(sc, tag, 'p95'):.1f}", f"{med(sc, tag, 'longest'):.1f}", f"{st.median(over):.0f} %", f"{med(sc, tag, 'pen_to_card'):.1f}", f"{med(sc, tag, 'lift'):.1f}", f"{st.median(live4):.1f}" if live4 else "-"]
        x = 80
        for (name, w), v in zip(cols, vals):
            g.text((x, y), v, font=(FB(13) if tag == "after" else F(13)), fill=(AFTER if tag == "after" else INK)); x += w
        y += 24
g.text((80, y + 14), "The bristle line is still drawn to the card every frame: what is left after is the card drawing about two million path pieces (about 33 ms at the end of the line).", font=F(12), fill=INK)
g.text((80, y + 34), "lift = the frame that settles the line into the page. For the bristle line it is the whole line made again as the page (about 2 s at this length); the live work does not change it.", font=F(12), fill=INK)
im.crop((0, 0, W, y + 70)).save(sys.argv[2])
