#!/usr/bin/env python3
"""The cut-out character from rig-parts-doc.py with its skeleton drawn and every part attached to a bone, and two saved poses, so the Rig
panel has its busy state (bones, parts, pose library) to show. Usage: rig-busy-doc.py out.frameling"""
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
bones = [
    {"id": "b_hips", "name": "Hips", "x": 640, "y": 420, "angle": -90, "length": 20},
    {"id": "b_spine", "name": "Spine", "parent": "b_hips", "x": 640, "y": 400, "angle": -90, "length": 140},
    {"id": "b_head", "name": "Head", "parent": "b_spine", "x": 640, "y": 260, "angle": -90, "length": 110},
    {"id": "b_larm", "name": "Left arm", "parent": "b_spine", "x": 600, "y": 270, "angle": 180, "length": 250},
    {"id": "b_rarm", "name": "Right arm", "parent": "b_spine", "x": 680, "y": 270, "angle": 0, "length": 230},
    {"id": "b_lleg", "name": "Left leg", "parent": "b_hips", "x": 595, "y": 420, "angle": 90, "length": 210},
    {"id": "b_rleg", "name": "Right leg", "parent": "b_hips", "x": 685, "y": 420, "angle": 90, "length": 210},
]
bind = {"Left leg": "b_lleg", "Right leg": "b_rleg", "Body": "b_spine", "Right arm": "b_rarm", "Head": "b_head", "Left arm": "b_larm"}
for l in layers:
    l["bind"] = {"rig": "rigL", "bone": bind[l["name"]]}
poses = [{"id": "p1", "name": "Wave", "pose": {"b_rarm": {"r": -70}}}, {"id": "p2", "name": "Stand tall", "pose": {"b_spine": {"r": 0}}}]
drawings["dr"] = {"id": "dr", "kind": "vector", "shapes": []}
layers.append({"id": "rigL", "name": "Bones", "kind": "vector", "visible": True, "locked": False, "opacity": 1, "onion": False, "rig": {"bones": bones, "poses": poses}, "cels": [{"id": "cr", "start": 0, "length": 24, "drawingId": "dr"}]})
doc = {"format": "frameling", "version": 5, "lineage": True, "id": "d_rig", "name": "Puppet", "width": W, "height": H, "fps": 12, "length": 24, "background": "#ffffff", "animated": True, "layers": layers, "drawings": drawings, "clips": [], "markers": [], "swatches": []}
with zipfile.ZipFile(sys.argv[1], "w") as z:
    z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "rig-ab", "created": "2026-12-01T00:00:00.000Z", "name": "Puppet"}))
    z.writestr("doc.json", json.dumps(doc))
