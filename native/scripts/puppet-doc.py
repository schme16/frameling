#!/usr/bin/env python3
"""A heavy bent puppet to time and look at: the kitchen sink's bent sleeve and its skeleton (nothing with pixels in it), the sleeve
drawn as 4,000 short brush strokes instead of one shape, so a bent drawing is the thing that costs.

  puppet-doc.py <out dir> [strokes]

Writes <out>/heavy-light.json and heavy-dark.json (plain documents, for today's renderer), heavy-light.frameling and heavy-dark.frameling
(the same, for the native renderer) and <out>/heavy.frameling (for the timings).
"""
import json
import math
import os
import random
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

here = Path(__file__).resolve().parent
src = here.parent / "goldens" / "render" / "docs" / "kitchen-sink-no-effects.frameling"
out = Path(sys.argv[1])
count = int(sys.argv[2]) if len(sys.argv) > 2 else 4000
out.mkdir(parents=True, exist_ok=True)
random.seed(7)
doc = json.loads(zipfile.ZipFile(src).read("doc.json"))
keep = {"Sleeve (bends)", "Hand (follows)", "Bones"}
doc["layers"] = [l for l in doc["layers"] if l["name"] in keep]
doc.pop("tileset", None)
used = {c["drawingId"] for l in doc["layers"] for c in l.get("cels", [])}
doc["drawings"] = {k: v for k, v in doc["drawings"].items() if k in used}
sleeve = next(l for l in doc["layers"] if l["name"] == "Sleeve (bends)")
shapes = doc["drawings"][sleeve["cels"][0]["drawingId"]]["shapes"]
cols = ["#9b7bff", "#7f5fe6", "#b79cff", "#6a4fd0", "#d0bdff", "#1d1b26"]
for i in range(count):
    x, y, a, n, pts = random.uniform(112, 206), random.uniform(68, 90), random.uniform(0, 6.28), 6, []
    for k in range(n):
        pts += [round(x + math.cos(a) * k * 0.8 + math.sin(k * 0.9) * 0.6, 2), round(y + math.sin(a) * k * 0.8, 2), round(0.3 + 0.5 * math.sin(k / n * 3.14), 2)]
    shapes.append({"id": f"hs{i}", "type": "stroke", "points": pts, "brush": {"size": random.choice([1.5, 2, 3]), "thinning": 0.5, "smoothing": 0.5, "streamline": 0.4, "taperStart": 0, "taperEnd": 0, "capStart": True, "capEnd": True}, "realPressure": True, "color": random.choice(cols), "opacity": 1})
def pack(path, d):
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "puppet-doc", "created": "2026-12-01T00:00:00.000Z", "name": "Heavy puppet"}))
        z.writestr("doc.json", json.dumps(d))


for theme, bg in (("light", "#ffffff"), ("dark", "#3a3d52")):
    d = dict(doc, background=bg)
    # The same file two ways: plain JSON for today's renderer's harness, and a .frameling for the native one (its reader turns the
    # file's compact point lists into the points the renderer reads).
    (out / f"heavy-{theme}.json").write_text(json.dumps(d))
    pack(out / f"heavy-{theme}.frameling", d)
pack(out / "heavy.frameling", dict(doc, background="#ffffff"))
print(f"{count} strokes on the sleeve, in {out}")
