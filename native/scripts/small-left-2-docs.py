#!/usr/bin/env python3
"""Makes the small drawings the native-small-left-2 side-by-sides open in both apps: python3 small-left-2-docs.py <outDir>."""
import json, os, sys, zipfile

out = sys.argv[1]
os.makedirs(out, exist_ok=True)


def rect(i, x0, y0, x1, y1, fill, **extra):
    return {"id": i, "type": "path", "paths": [{"closed": True, "points": [{"x": x0, "y": y0}, {"x": x1, "y": y0}, {"x": x1, "y": y1}, {"x": x0, "y": y1}]}], "fill": fill, "stroke": {"color": "#1d1b26", "width": 2, "join": "round", "cap": "round"}, "opacity": 1, **extra}


def layer(i, name, cels, **extra):
    return {"id": i, "name": name, "kind": "vector", "visible": True, "locked": False, "opacity": 1, "cels": cels, **extra}


def doc(name, layers, drawings, **extra):
    d = {"format": "frameling", "version": 5, "lineage": True, "id": "d_" + name, "name": name, "width": 640, "height": 400, "fps": 12, "length": 12, "background": "#ffffff", "layers": layers, "drawings": drawings, "clips": [], "markers": [], "swatches": []}
    d.update(extra)
    return d


def save(name, d):
    path = os.path.join(out, name + ".frameling")
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "small-left-2", "created": "2026-12-01T00:00:00.000Z", "name": name}))
        z.writestr("doc.json", json.dumps(d))


def vd(i, shapes):
    return {"id": i, "kind": "vector", "shapes": shapes}


# A flapping thing: three drawings in a row on one layer (symbols from the whole animation, and the morph switch).
walk = vd("w1", [rect("s1", 80, 120, 200, 240, "#ffc94a")])
walk2 = vd("w2", [rect("s2", 240, 100, 380, 260, "#ff6f91")])
walk3 = vd("w3", [rect("s3", 420, 140, 540, 280, "#5ab8ff")])
save("frames", doc("frames", [layer("l1", "Walk", [{"id": "c1", "start": 0, "length": 4, "drawingId": "w1"}, {"id": "c2", "start": 4, "length": 4, "drawingId": "w2"}, {"id": "c3", "start": 8, "length": 4, "drawingId": "w3"}])], {"w1": walk, "w2": walk2, "w3": walk3}))
# The same with the first stretch morphing into the next.
save("morph", doc("morph", [layer("l1", "Walk", [{"id": "c1", "start": 0, "length": 6, "drawingId": "w1", "tween": {"ease": "linear", "kind": "shape"}}, {"id": "c2", "start": 6, "length": 6, "drawingId": "w2"}])], {"w1": walk, "w2": walk2}))
# A repeat round a ring, and its centre to move.
save("repeat", doc("repeat", [layer("l1", "Shape", [{"id": "c1", "start": 0, "length": 1, "drawingId": "r1"}])], {"r1": vd("r1", [rect("rs", 300, 70, 350, 120, "#ffc94a", repeat={"kind": "ring", "count": 8, "cx": 320.0, "cy": 200.0})])}, length=1))
# Two shapes, one with a gradient already.
grad = {"kind": "linear", "stops": [{"at": 0, "color": "#ff6f91"}, {"at": 1, "color": "#5ab8ff"}], "from": {"x": 120, "y": 150}, "to": {"x": 280, "y": 150}}
save("gradient", doc("gradient", [layer("l1", "Shapes", [{"id": "c1", "start": 0, "length": 1, "drawingId": "g1"}])], {"g1": vd("g1", [rect("a", 120, 100, 280, 300, "#ff6f91"), rect("b", 360, 100, 520, 300, "#9be564")])}, length=1))
# Perspective guides with two vanishing points.
save("perspective", doc("perspective", [layer("l1", "Shape", [{"id": "c1", "start": 0, "length": 1, "drawingId": "p1"}])], {"p1": vd("p1", [rect("ps", 260, 150, 380, 270, "#ffc94a")])}, length=1, perspective={"points": [{"x": 80, "y": 170}, {"x": 560, "y": 170}]}))
print("made", out)
