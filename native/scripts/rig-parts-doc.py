#!/usr/bin/env python3
"""Writes the cut-out character the rig clips are made on: a head, a body, two arms and two legs, each on a layer of its own, as a
.frameling file (a zip of a manifest and doc.json). Usage: rig-parts-doc.py out.frameling"""
import json, sys, zipfile

W, H = 1280, 720

def ring(x, y, w, h, r):
    # A rounded box as a closed path of points (corners cut in a few steps).
    import math
    pts = []
    for cx, cy, a0 in ((x + w - r, y + r, -90), (x + w - r, y + h - r, 0), (x + r, y + h - r, 90), (x + r, y + r, 180)):
        for k in range(0, 7):
            a = math.radians(a0 + k * 15)
            pts.append({"x": round(cx + r * math.cos(a), 2), "y": round(cy + r * math.sin(a), 2)})
    return {"points": pts, "closed": True}

parts = [
    ("Left leg", 560, 400, 70, 230, "#556b8a", 30),
    ("Right leg", 650, 400, 70, 230, "#556b8a", 30),
    ("Body", 540, 200, 200, 220, "#4a90c8", 50),
    ("Right arm", 720, 240, 200, 64, "#e0707f", 30),
    ("Head", 570, 70, 140, 140, "#f1cf9b", 60),
    # Last on the list is the top layer, which is the one picked when the file opens: the arm that will bend.
    ("Left arm", 340, 240, 230, 64, "#e0707f", 30),
]
layers, drawings = [], {}
for i, (name, x, y, w, h, col, r) in enumerate(parts):
    did = f"d{i}"
    drawings[did] = {"id": did, "kind": "vector", "shapes": [{"id": f"s{i}", "type": "fill", "paths": [ring(x, y, w, h, r)], "color": col, "opacity": 1}]}
    layers.append({"id": f"l{i}", "name": name, "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": [{"id": f"c{i}", "start": 0, "length": 24, "drawingId": did}]})
doc = {"format": "frameling", "version": 5, "lineage": True, "id": "d_rig", "name": "Puppet", "width": W, "height": H, "fps": 12, "length": 24, "background": "#ffffff", "animated": True, "layers": layers, "drawings": drawings, "clips": [], "markers": [], "swatches": []}
with zipfile.ZipFile(sys.argv[1], "w") as z:
    z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "rig-ab", "created": "2026-12-01T00:00:00.000Z", "name": "Puppet"}))
    z.writestr("doc.json", json.dumps(doc))
