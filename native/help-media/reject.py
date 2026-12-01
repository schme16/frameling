#!/usr/bin/env python3
"""Finds the pictures and posters that show a stand-in: a panel or a toast that says "Not in the native app yet", or a drawing that did
not open. Those topics cannot be shown from the native app today, so their files are moved to <dir>/_rejected and the list is printed.

  reject.py <dir> [--move]
"""
import glob, os, re, shutil, subprocess, sys, tempfile
d = sys.argv[1]
move = "--move" in sys.argv
# A toast, a greyed tip or a damaged file always means the feature is not shown. The "Not in the native app yet" heading of a panel is
# only the subject when it is one of these panels' own topics (the Tileset one sits in the dock of every picture of the right side).
BAD = re.compile(r"(is|are)\s+not\s+in\s+the\s+native\s+app|looks\s+damaged|could\s+not\s+open", re.I)
STAND_IN_TOPICS = {"tileset", "draw-on", "clip-play", "convert-to-pixels", "camera", "canvas-notes", "pixel-preview", "pixel-preview-boards",
                   "pixel-slices", "quill-pet", "quill-wake", "symbols", "symbols-pixel", "symbols-frames", "tilemaps", "tile-mode", "tile-grid",
                   "tile-collision", "tile-values", "tile-terrains", "export-tileset"}


def ocr(path):
    t = tempfile.mktemp(suffix=".png")
    subprocess.run(["convert", path, "-resize", "200%", "-colorspace", "Gray", "-normalize", t], check=True)
    r = subprocess.run(["tesseract", t, "-", "--psm", "11"], capture_output=True, text=True)
    os.unlink(t)
    return r.stdout


def clip_frames(mp4):
    out = []
    t = tempfile.mkdtemp()
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", mp4, "-vf", "fps=1.5", os.path.join(t, "f%02d.png")])
    return sorted(glob.glob(os.path.join(t, "f*.png")))


bad = {}
for f in sorted(glob.glob(os.path.join(d, "*.png"))):
    n = os.path.basename(f)
    if "-poster" in n:
        continue
    topic = n.rsplit("-", 1)[0]
    if topic in STAND_IN_TOPICS:
        bad[topic] = "its panel is a stand-in"
    elif BAD.search(ocr(f).replace("\n", " ")):
        bad[topic] = "stand-in in the picture"
for f in sorted(glob.glob(os.path.join(d, "*-dark.mp4"))):
    n = os.path.basename(f)[:-9]
    if n in STAND_IN_TOPICS:
        bad[n] = "its panel is a stand-in"
        continue
    fr = clip_frames(f)
    for x in fr[len(fr) // 3 :: max(1, len(fr) // 3)][:2] + fr[-1:]:
        if BAD.search(ocr(x).replace("\n", " ")):
            bad[n] = "stand-in in the clip"
            break
for n, why in sorted(bad.items()):
    print(n, why)
    if move:
        os.makedirs(os.path.join(d, "_rejected"), exist_ok=True)
        for f in glob.glob(os.path.join(d, n + "-*")):
            if os.path.isfile(f):
                shutil.move(f, os.path.join(d, "_rejected", os.path.basename(f)))
print(len(bad), "topics show a stand-in")
