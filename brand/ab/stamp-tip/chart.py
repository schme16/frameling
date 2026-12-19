#!/usr/bin/env python3
"""chart.py SUMMARY.json OUT.png: before and after of the live picture while a stamp line grows (ms a frame by points drawn), with the
single runs thin and the median thick, and a small table of the frame times. Reads summary.json from analyze.py."""
import json, sys, statistics as st
from PIL import Image, ImageDraw, ImageFont

d = json.load(open(sys.argv[1]))
F = lambda n: ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", n)
FB = lambda n: ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", n)
INK, GRID, BEFORE, AFTER = "#1b1f27", "#e3e6eb", "#8a8f98", "#2f6fdd"
W, H = 1600, 1920
im = Image.new("RGB", (W, H), "#ffffff"); g = ImageDraw.Draw(im)
g.text((40, 24), "Tipped lines: what one live picture costs while the line grows, before and after", font=FB(24), fill=INK)
g.text((40, 58), "GTX 1080, Xvfb, 1400x900 window, a 5,000 point scribble, release builds, each run alone under the timing lock, alternated before and after. Thin lines are single runs, thick the median.", font=F(15), fill=INK)

def runs(sc, tag):
    return [r for _, r in d.get(f"{sc}/{tag}", [])]

def series(sc, tag):
    """ms by thousands of points, for each run."""
    out = []
    for r in runs(sc, tag):
        out.append({int(k): v for k, v in r["live"].items()})
    return out

def panel(x0, y0, w, h, title, sub, sc, ymax):
    g.text((x0, y0 - 56), title, font=FB(18), fill=INK)
    g.text((x0, y0 - 30), sub, font=F(13), fill=INK)
    xs = [0, 1, 2, 3, 4]
    px = lambda k: x0 + w * k / 4
    py = lambda v: y0 + h - h * min(v, ymax) / ymax
    for t in range(0, int(ymax) + 1, int(ymax // 5)):
        g.line((x0, py(t), x0 + w, py(t)), fill=GRID); g.text((x0 - 38, py(t) - 8), str(t), font=F(12), fill=INK)
    for k in xs:
        g.text((px(k) - 10, y0 + h + 6), f"{k}k", font=F(12), fill=INK)
    g.text((x0 + w / 2 - 60, y0 + h + 26), "points drawn so far", font=F(12), fill=INK)
    g.text((x0 - 38, y0 - 14), "ms", font=F(12), fill=INK)
    for tag, col in (("before", BEFORE), ("after", AFTER)):
        ss = series(sc, tag)
        for s in ss:
            pts = [(px(k), py(s[k])) for k in xs if k in s]
            if len(pts) > 1: g.line(pts, fill=col, width=1)
        med = [(px(k), py(st.median([s[k] for s in ss if k in s]))) for k in xs if any(k in s for s in ss)]
        if len(med) > 1: g.line(med, fill=col, width=4)
        if med:
            m4 = st.median([s[4] for s in ss if 4 in s]) if any(4 in s for s in ss) else None
            if m4 is not None:
                g.text((med[-1][0] - 90, med[-1][1] + (-24 if tag == "after" else 8)), f"{tag} {m4:.1f}", font=FB(14), fill=col)
    g.rectangle((x0 + 12, y0 + 8, x0 + 28, y0 + 14), fill=BEFORE); g.text((x0 + 34, y0 + 2), "before", font=F(13), fill=INK)
    g.rectangle((x0 + 100, y0 + 8, x0 + 116, y0 + 14), fill=AFTER); g.text((x0 + 122, y0 + 2), "after", font=F(13), fill=INK)

panel(80, 150, 640, 330, "Default stamp brush (leaf, size 8, spacing 1.1)", "3,000 stamps are reached after about 900 points; past it they are spread over the line", "stamp", 120)
panel(860, 150, 640, 330, "Wider spaced stamps (spacing 3)", "stays under 3,000 stamps for most of the line", "stamp3", 120)
panel(80, 600, 640, 330, "Wider spaced stamps, mirror drawing both ways", "four lines at once", "mirror-stamp3", 440)
panel(860, 600, 640, 330, "Nib tip", "only the shared line layout got faster", "nib", 80)
panel(80, 1050, 640, 330, "Along the line, repeated", "only the shared line layout got faster", "along-repeat", 80)
panel(860, 1050, 640, 330, "Edged tip (chain)", "only the shared line layout got faster", "edged", 110)

def med(sc, tag, k):
    v = [r[k] for r in runs(sc, tag) if r.get(k) is not None]
    return st.median(v) if v else None
y0 = 1440
g.text((80, y0), "Frames while the 5,000 point line was drawn (medians of the runs)", font=FB(18), fill=INK)
cols = [("", 400), ("runs", 70), ("median frame ms", 170), ("95th pct ms", 130), ("longest ms", 120), ("frames over 20 ms", 170), ("pen to card ms", 140), ("lift ms", 100)]
x = 80
for name, w in cols:
    g.text((x, y0 + 36), name, font=FB(13), fill=INK); x += w
g.line((80, y0 + 58, 1500, y0 + 58), fill=INK)
label = {"stamp": "default stamp", "stamp3": "stamp, spacing 3", "mirror-stamp3": "stamp, spacing 3, mirror both ways", "nib": "nib", "along-repeat": "along the line (repeat)", "edged": "edged"}
y = y0 + 66
for sc in ("stamp", "stamp3", "mirror-stamp3", "nib", "along-repeat", "edged"):
    for tag in ("before", "after"):
        rs = runs(sc, tag)
        if not rs: continue
        over = [r["over20"] / r["frames"] * 100 for r in rs if r.get("frames")]
        vals = [f"{label[sc]}, {tag}", str(len(rs)), f"{med(sc, tag, 'median'):.1f}", f"{med(sc, tag, 'p95'):.1f}", f"{med(sc, tag, 'longest'):.1f}", f"{st.median(over):.0f} %", f"{med(sc, tag, 'pen_to_card'):.1f}", f"{med(sc, tag, 'lift'):.1f}"]
        x = 80
        for (name, w), v in zip(cols, vals):
            g.text((x, y), v, font=(FB(13) if tag == "after" else F(13)), fill=(AFTER if tag == "after" else INK)); x += w
        y += 24
g.text((80, y + 10), "Median frame: most frames are pointer moves where no new live picture fits (the line arrives faster than pictures are made), so a slow line shows as frames over 20 ms and a long pen to card.", font=F(12), fill=INK)
g.text((80, y + 30), "lift = the frame that settles the line into the page, a whole-line redraw the live-picture work does not touch (where it moved, the faster shared line layout did it).", font=F(12), fill=INK)
im.save(sys.argv[2])
