#!/usr/bin/env python3
"""Makes the heavy documents the performance runs use (both apps open the same files).

    python3 native/scripts/perf-docs.py OUTDIR [name ...]

vec-stress   40 layers x 240 keys in nested folders, three shapes a key (the Electron sweep's stress document)
pix-stress   a 2000 x 2000 sprite, 100 frames, an 800 x 800 block of flat colour cells on each
vec-big      one frame, 20,000 brush lines (a very full page)
layers-300   300 layers, 30 frames
tiles-mid    the same at 200 x 200 (40,000 cells, 3,200 x 3,200)
tiles-big    a 400 x 400 tilemap (160,000 cells), 4 layers, on a 6,400 x 6,400 page
fx-heavy     12 layers that each carry soften, glow, shadow and colour adjust, 24 frames
tips-mixed   300 lines a frame with stamp, watercolour, bristle, nib and chalk tips (the shapes a tip is made of), 6 frames

The four corners of the stress set (native round 1, 4 Dec 2026), each with its own answer to "how big" and "how deep a history":

    small-shallow       `small`        one layer, 12 frames, a few shapes a frame
    small-huge-history  `small`        then `make-history` (below) puts 4,000 steps behind it
    large-shallow       `vec-stress`   40 layers x 240 keys, 9,600 drawings. Also `long-clip` (480 frames), `symbols-300`
                                       (300 symbols, 600 instances) and `pix-huge` (4,096 x 4,096 pixel layers)
    large-huge-history  `vec-stress`   then `make-history` puts 4,000 steps behind it

small        1280 x 720, one layer, 12 frames, three shapes a frame
long-clip    480 frames, 8 layers, a key every 2 frames, a few shapes each
symbols-300  300 symbols (12 frames, 2 layers each) and a stage layer of 600 instances over 120 frames
pix-huge     4,096 x 4,096 page, two layers x four frames of full-page pixel drawings (about 0.5 GB open; named on its own, not in the default set)

A history is made natively (there is no Python writer for undo steps): `scripts/perf-corners.sh OUTDIR` builds the plain
documents with this file, then runs the `make-history` example (fl-render) over `small` and `vec-stress`.
"""
import json, math, os, random, sys, zipfile, io
from PIL import Image

BRUSH = {"size": 6, "thinning": 0.6, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": True, "capEnd": True}
_n = [0]
def nid(p):
    _n[0] += 1
    return f"{p}{_n[0]:x}"
def hexc(i):
    return "#%06x" % ((i * 2654435761 >> 8) & 0xffffff)
def blob(cx, cy, r, i):
    pts = []
    for k in range(6):
        a = k / 6 * math.pi * 2
        x, y = cx + math.cos(a) * r, cy + math.sin(a) * r
        pts.append({"x": x, "y": y, "c1": {"x": x - math.sin(a) * r * .3, "y": y + math.cos(a) * r * .3}, "c2": {"x": x + math.sin(a) * r * .3, "y": y - math.cos(a) * r * .3}})
    return {"id": nid("s"), "type": "path", "fill": hexc(i + 7), "stroke": {"color": "#1d1b26", "width": 3, "join": "round", "cap": "round"}, "opacity": 1, "paths": [{"closed": True, "points": pts}]}
def line(x, y, i, brush=BRUSH, n=24):
    return {"id": nid("s"), "type": "stroke", "color": hexc(i + 3), "opacity": 1, "brush": brush,
            "points": [{"x": x + k * 5, "y": y + math.sin(k / 3 + i) * 14, "p": 0.5} for k in range(n)]}
def vlayer(name):
    return {"id": nid("l"), "name": name, "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": []}
def base(name, w, h, length, fps=12, bg="#ffffff"):
    return {"format": "frameling", "version": 5, "lineage": True, "id": nid("d"), "name": name, "width": w, "height": h, "fps": fps, "length": length,
            "animated": length > 1, "background": bg, "layers": [], "drawings": {}, "clips": [], "markers": [], "swatches": []}
def write(path, doc, pngs=None):
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
        z.writestr("manifest.json", json.dumps({"format": "frameling", "version": doc["version"], "app": "perf-docs", "created": "2026-12-02T00:00:00.000Z", "name": doc["name"]}))
        z.writestr("doc.json", json.dumps(doc))
        for n, b in (pngs or {}).items():
            z.writestr(n, b, compress_type=zipfile.ZIP_STORED)

def vec_stress():
    d = base("stress", 1280, 720, 240); d["folders"] = {}
    for b in range(8):
        fid = f"fold{b}"; d["folders"][fid] = {"id": fid, "name": f"Group {b}", "visible": True, "opacity": 1}
        if b >= 4: d["folders"][fid]["parent"] = f"fold{b-4}"
    for b in [0, 4, 1, 5, 2, 6, 3, 7]:
        for j in range(5):
            i = b * 5 + j; L = vlayer(f"Layer {i+1}"); L["folder"] = f"fold{b}"
            for f in range(240):
                x = 100 + ((i * 29) % 900) + 40 * math.sin(f / 10 + i); y = 80 + ((i * 17) % 500) + 30 * math.cos(f / 8)
                dr = {"id": nid("v"), "kind": "vector", "shapes": [blob(x, y, 28, i), line(x - 40, y + 40, i + f), blob(x + 60, y + 20, 14, f)]}
                d["drawings"][dr["id"]] = dr
                L["cels"].append({"id": nid("c"), "start": f, "length": 1, "drawingId": dr["id"]})
            d["layers"].append(L)
    return d, None

def pix_stress():
    W = H = 2000; frames = 100; bw = bh = 800
    d = base("stress pixel", W, H, frames); d["layers"] = []
    L = {"id": nid("l"), "name": "Sprite", "kind": "pixel", "visible": True, "locked": False, "opacity": 1, "pixelSize": 1, "cels": []}
    PAL = [((k * 53) & 255, (k * 97) & 255, (k * 29 + 60) & 255) for k in range(16)]
    pngs = {}
    for f in range(frames):
        im = Image.new("RGBA", (bw, bh), (0, 0, 0, 0)); px = im.load()
        for cy in range(bh // 8):
            for cx in range(bw // 8):
                if (cx + cy + f) % 7 == 0: continue
                c = PAL[(cx * 31 + cy * 17 + f) % 16] + (255,)
                for yy in range(cy * 8, cy * 8 + 8):
                    for xx in range(cx * 8, cx * 8 + 8): px[xx, yy] = c
        buf = io.BytesIO(); im.save(buf, "PNG", compress_level=1)
        did = nid("p"); pngs[f"pixels/{did}.png"] = buf.getvalue()
        d["drawings"][did] = {"id": did, "kind": "pixel", "x": 600, "y": 600, "width": bw, "height": bh, "pixels": f"pixels/{did}.png"}
        L["cels"].append({"id": nid("c"), "start": f, "length": 1, "drawingId": did})
    d["layers"].append(L)
    return d, pngs

def vec_big():
    random.seed(3); d = base("big page", 1280, 720, 1)
    L = vlayer("Lines"); shapes = []
    for i in range(20000):
        x, y = random.uniform(0, 1200), random.uniform(0, 700)
        shapes.append(line(x, y, i, dict(BRUSH, size=random.choice([2, 3, 6])), 18))
    dr = {"id": nid("v"), "kind": "vector", "shapes": shapes}; d["drawings"][dr["id"]] = dr
    L["cels"].append({"id": nid("c"), "start": 0, "length": 1, "drawingId": dr["id"]}); d["layers"].append(L)
    return d, None

def layers_300():
    d = base("many layers", 1280, 720, 30)
    for i in range(300):
        L = vlayer(f"Layer {i+1}")
        for f in range(0, 30, 5):
            x = 60 + (i * 37) % 1100; y = 60 + (i * 53) % 600
            dr = {"id": nid("v"), "kind": "vector", "shapes": [blob(x + f * 3, y, 20, i), line(x - 30, y + 30, i + f)]}
            d["drawings"][dr["id"]] = dr; L["cels"].append({"id": nid("c"), "start": f, "length": 5, "drawingId": dr["id"]})
        d["layers"].append(L)
    return d, None

def tiles_big(cols=400):
    rows = cols; T = 16
    d = base("big level", cols * T, rows * T, 8, fps=8, bg="#9fdcff"); d["version"] = 3
    pngs = {}; tiles = []
    for k in range(1, 7):
        im = Image.new("RGBA", (T, T)); px = im.load()
        for y in range(T):
            for x in range(T): px[x, y] = ((k * 40) & 255, (x * 12 + k * 20) & 255, (y * 12 + 90) & 255, 255)
        buf = io.BytesIO(); im.save(buf, "PNG"); did = nid("p"); pngs[f"pixels/{did}.png"] = buf.getvalue()
        d["drawings"][did] = {"id": did, "kind": "pixel", "width": T, "height": T, "pixels": f"pixels/{did}.png"}
        tiles.append({"key": k, "name": f"Tile {k}", "frames": [{"drawingId": did, "duration": 1}]})
    d["tileset"] = {"tileWidth": T, "tileHeight": T, "tiles": tiles, "nextKey": 7}
    random.seed(5)
    for l in range(4):
        cells = [random.choice([0, 1, 2, 3, 4, 5, 6]) if l == 0 or random.random() < .3 else 0 for _ in range(cols * rows)]
        dr = {"id": nid("t"), "kind": "tilemap", "columns": cols, "rows": rows, "cells": cells}; d["drawings"][dr["id"]] = dr
        d["layers"].append({"id": nid("l"), "name": f"Level {l+1}", "kind": "tilemap", "pixelSize": 1, "visible": True, "locked": False, "opacity": 1, "cels": [{"id": nid("c"), "start": 0, "length": 8, "drawingId": dr["id"]}]})
    return d, pngs

def fx_heavy():
    d = base("effects heavy", 1280, 720, 24)
    for i in range(12):
        L = vlayer(f"Fx {i+1}")
        for f in range(0, 24, 4):
            x = 100 + (i * 97) % 1000; y = 100 + (i * 61) % 500
            dr = {"id": nid("v"), "kind": "vector", "shapes": [blob(x + f * 4, y, 60, i), blob(x + 90, y + 30, 40, i + 1), line(x - 40, y + 80, i + f)]}
            d["drawings"][dr["id"]] = dr; L["cels"].append({"id": nid("c"), "start": f, "length": 4, "drawingId": dr["id"]})
        L["effects"] = [{"id": nid("e"), "kind": k, "values": {}} for k in ("blur", "glow", "shadow", "adjust")]
        d["layers"].append(L)
    return d, None

TIPS = [{"kind": "stamp", "shape": "leaf"}, {"kind": "watercolour"}, {"kind": "bristle", "count": 12}, {"kind": "nib"}, {"kind": "chalk"}]
def tips_mixed():
    random.seed(11); d = base("tips", 1280, 720, 6)
    L = vlayer("Tips")
    for f in range(6):
        shapes = []
        for i in range(300):
            x, y = random.uniform(0, 1100), random.uniform(0, 650)
            shapes.append(line(x, y, i, dict(BRUSH, size=14, tip=dict(TIPS[i % len(TIPS)])), 30))
        dr = {"id": nid("v"), "kind": "vector", "shapes": shapes}; d["drawings"][dr["id"]] = dr
        L["cels"].append({"id": nid("c"), "start": f, "length": 1, "drawingId": dr["id"]})
    d["layers"].append(L)
    return d, None

def tiles_mid():
    return tiles_big(200)

def small():
    d = base("small", 1280, 720, 12)
    L = vlayer("Sketch")
    for f in range(12):
        x = 200 + f * 60; y = 300 + math.sin(f / 2) * 80
        dr = {"id": nid("v"), "kind": "vector", "shapes": [blob(x, y, 40, f), line(x - 60, y + 70, f), blob(x + 120, y - 20, 22, f + 3)]}
        d["drawings"][dr["id"]] = dr; L["cels"].append({"id": nid("c"), "start": f, "length": 1, "drawingId": dr["id"]})
    d["layers"].append(L)
    return d, None

def long_clip():
    d = base("long clip", 1280, 720, 480)
    for i in range(8):
        L = vlayer(f"Layer {i+1}")
        for f in range(0, 480, 2):
            x = 100 + ((i * 131) % 900) + 60 * math.sin(f / 15 + i); y = 100 + ((i * 71) % 450) + 40 * math.cos(f / 11)
            dr = {"id": nid("v"), "kind": "vector", "shapes": [blob(x, y, 30, i + f), line(x - 50, y + 50, i + f), blob(x + 70, y + 10, 16, f)]}
            d["drawings"][dr["id"]] = dr; L["cels"].append({"id": nid("c"), "start": f, "length": 2, "drawingId": dr["id"]})
        d["layers"].append(L)
    return d, None

def symbols_300():
    d = base("many symbols", 1280, 720, 120); d["symbols"] = {}
    for k in range(300):
        layers = []
        for j in range(2):
            L = vlayer(f"Part {j+1}")
            for f in range(0, 12, 3):
                dr = {"id": nid("v"), "kind": "vector", "shapes": [blob(0, 0, 14 + j * 6, k + f), line(-20, 18, k + f + j, n=10)]}
                d["drawings"][dr["id"]] = dr; L["cels"].append({"id": nid("c"), "start": f, "length": 3, "drawingId": dr["id"]})
            layers.append(L)
        sid = nid("y"); d["symbols"][sid] = {"id": sid, "name": f"Symbol {k+1}", "layers": layers, "length": 12, "origin": {"x": 0, "y": 0}}
    ids = list(d["symbols"])
    L = vlayer("Stage")
    for f in range(120):
        shapes = []
        for n in range(5):
            k = (f * 5 + n) % 300
            shapes.append({"id": nid("s"), "type": "instance", "symbolId": ids[k], "transform": {"x": 80 + (k * 37) % 1100, "y": 80 + (k * 53 + f * 3) % 560, "scaleX": 1, "scaleY": 1, "rotation": 0, "skew": 0}, "opacity": 1, "play": "loop", "firstFrame": 0})
        dr = {"id": nid("v"), "kind": "vector", "shapes": shapes}; d["drawings"][dr["id"]] = dr
        L["cels"].append({"id": nid("c"), "start": f, "length": 1, "drawingId": dr["id"]})
    d["layers"].append(L)
    return d, None

def pix_huge():
    import numpy as np
    W = H = 4096; frames = 4
    d = base("huge pixel", W, H, frames); d["layers"] = []
    rng = np.random.default_rng(7)
    pngs = {}
    for li in range(2):
        L = {"id": nid("l"), "name": f"Pixels {li+1}", "kind": "pixel", "visible": True, "locked": False, "opacity": 1, "pixelSize": 1, "cels": []}
        for f in range(frames):
            cells = rng.integers(0, 255, size=(W // 16, H // 16, 4), dtype=np.uint8); cells[..., 3] = 255
            arr = np.kron(cells, np.ones((16, 16, 1), dtype=np.uint8))
            buf = io.BytesIO(); Image.fromarray(arr, "RGBA").save(buf, "PNG", compress_level=1)
            did = nid("p"); pngs[f"pixels/{did}.png"] = buf.getvalue()
            d["drawings"][did] = {"id": did, "kind": "pixel", "x": 0, "y": 0, "width": W, "height": H, "pixels": f"pixels/{did}.png"}
            L["cels"].append({"id": nid("c"), "start": f, "length": 1, "drawingId": did})
        d["layers"].append(L)
    return d, pngs

MAKERS = {"small": small, "long-clip": long_clip, "symbols-300": symbols_300, "pix-huge": pix_huge, "tiles-mid": tiles_mid, "vec-stress": vec_stress, "pix-stress": pix_stress, "vec-big": vec_big, "layers-300": layers_300, "tiles-big": tiles_big, "fx-heavy": fx_heavy, "tips-mixed": tips_mixed}
if __name__ == "__main__":
    out = sys.argv[1]; names = sys.argv[2:] or [n for n in MAKERS if n != "pix-huge"]
    os.makedirs(out, exist_ok=True)
    for n in names:
        d, pngs = MAKERS[n](); p = os.path.join(out, n + ".frameling"); write(p, d, pngs)
        print(n, os.path.getsize(p) // 1024, "KiB")
