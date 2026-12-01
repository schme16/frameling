#!/usr/bin/env python3
"""Moves finished media from a shoot.py output folder into native/help/, topic by topic, when both themes are there and the kind (picture or
clip) is the one the topic has today in public/help: install.py <srcDir> [--skip a,b] [--only a,b]. Prints what it took and what it left."""
import glob, os, shutil, sys
root = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
src = sys.argv[1]
skip = set(sys.argv[sys.argv.index("--skip") + 1].split(",")) if "--skip" in sys.argv else set()
only = set(sys.argv[sys.argv.index("--only") + 1].split(",")) if "--only" in sys.argv else None
names = sorted({os.path.basename(f).rsplit("-", 1)[0] for f in glob.glob(os.path.join(src, "*-dark.png")) + glob.glob(os.path.join(src, "*-dark.mp4"))})
took, left = [], []
for n in names:
    if n in skip or (only is not None and n not in only):
        continue
    clip = os.path.exists(os.path.join(src, f"{n}-dark.mp4"))
    ext = "mp4" if clip else "png"
    need = [f"{n}-{t}.{ext}" for t in ("dark", "light")] + ([f"{n}-{t}-poster.png" for t in ("dark", "light")] if clip else [])
    if not all(os.path.exists(os.path.join(src, f)) for f in need):
        left.append((n, "a file is missing"))
        continue
    if not os.path.exists(os.path.join(root, "public/help", f"{n}-dark.{ext}")):
        left.append((n, f"today's topic is not a {'clip' if clip else 'picture'}"))
        continue
    for f in need:
        shutil.copy(os.path.join(src, f), os.path.join(root, "native/help", f))
    took.append(n)
print("took", len(took), ":", " ".join(took))
for n, why in left:
    print("left", n, why)
