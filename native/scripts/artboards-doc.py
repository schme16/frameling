#!/usr/bin/env python3
"""Writes the little film the artboard clips are made on: a hero in three poses on three boards (the first open), with the open
board's clips and clip flow, as a .frameling file (a zip of a manifest and doc.json). Usage: artboards-doc.py out.frameling"""
import json, math, sys, zipfile

def blob(id_, x, y, w, h, fill):
    return {"id": id_, "type": "fill", "paths": [{"points": [{"x": x, "y": y}, {"x": x + w, "y": y}, {"x": x + w, "y": y + h}, {"x": x, "y": y + h}], "closed": True}], "color": fill, "opacity": 1}

def disc(id_, cx, cy, r, fill):
    pts = [{"x": round(cx + r * math.cos(a * math.pi / 12), 2), "y": round(cy + r * math.sin(a * math.pi / 12), 2)} for a in range(24)]
    return {"id": id_, "type": "fill", "paths": [{"points": pts, "closed": True}], "color": fill, "opacity": 1}

def hero(tag, lean, lift, body, W=360, H=270):
    # A round hero: body, head, two feet; `lean` tilts the head, `lift` raises it (a jump).
    cx = W / 2
    return [
        blob(f"{tag}f1", cx - 50 + lean, H - 40 - lift * 0.4, 36, 18, "#3a3550"),
        blob(f"{tag}f2", cx + 14 + lean, H - 40 - lift * 0.4, 36, 18, "#3a3550"),
        disc(f"{tag}b", cx + lean * 0.5, H - 100 - lift, 52, body),
        disc(f"{tag}h", cx + lean, H - 170 - lift, 36, "#f6d8b0"),
        disc(f"{tag}e", cx + lean + 12, H - 176 - lift, 5, "#1d1b26"),
    ]

def board(tag, name, lean, lift, body, x, y, bg, clips=None, W=360, H=270, length=12):
    d = {"id": f"d{tag}", "kind": "vector", "shapes": hero(tag, lean, lift, body, W, H)}
    layer = {"id": f"l{tag}", "name": "Hero", "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": [{"id": f"c{tag}", "start": 0, "length": length, "drawingId": d["id"]}]}
    return d, layer, {"width": W, "height": H, "background": bg, "length": length, "fps": 12, "layers": [layer], "clips": clips or [], "markers": []}, {"id": f"ab{tag}", "name": name, "x": x, "y": y}

clips = [
    {"id": "clIdle", "name": "Idle", "start": 0, "end": 3, "loop": True},
    {"id": "clJump", "name": "Jump", "start": 4, "end": 7, "loop": False},
    {"id": "clLand", "name": "Land", "start": 8, "end": 11, "loop": False},
]
d1, l1, c1, a1 = board("1", "Hero idle", 0, 0, "#ff9e3d", 0, 0, "#fff7e6", clips)
d2, l2, c2, a2 = board("2", "Hero run", 26, 0, "#4f9a45", 420, 0, "#e8f6e6")
d3, l3, c3, a3 = board("3", "Hero jump", 0, 60, "#6fb8ff", 840, 0, "#e6f1ff", W=360, H=270)
# The open board's frames: idle, then a jump, then a landing.
extra = []
for k, (lean, lift) in enumerate([(0, 0), (0, 0), (0, 40), (0, 70), (0, 40), (0, 0)]):
    extra.append({"id": f"dx{k}", "kind": "vector", "shapes": hero(f"x{k}", lean, lift, "#ff9e3d")})
cels = [{"id": f"cx{k}", "start": k * 2, "length": 2, "drawingId": f"dx{k}"} for k in range(6)]
l1["cels"] = cels
c1["layers"] = [l1]
flow = {
    "start": "clIdle",
    "transitions": [
        {"id": "t1", "from": "clIdle", "to": "clJump", "when": "trigger", "trigger": "jump"},
        {"id": "t2", "from": "clJump", "to": "clLand", "when": "end"},
        {"id": "t3", "from": "clLand", "to": "clIdle", "when": "end"},
    ],
    "inputs": [{"name": "grounded", "kind": "toggle", "start": True}],
}
doc = {
    "format": "frameling", "version": 5, "lineage": True, "id": "d_boards", "name": "Hero", "width": 360, "height": 270, "fps": 12, "length": 12, "background": "#fff7e6",
    "animated": True, "layers": [l1], "drawings": {d["id"]: d for d in [d1, d2, d3] + extra}, "clips": clips, "markers": [], "swatches": [], "flow": flow,
    "artboards": [a1, {**a2, "content": c2}, {**a3, "content": c3}], "activeArtboard": "ab1",
}
with zipfile.ZipFile(sys.argv[1], "w") as z:
    z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "artboards-ab", "created": "2026-12-01T00:00:00.000Z", "name": "Hero"}))
    z.writestr("doc.json", json.dumps(doc))
