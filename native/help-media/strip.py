#!/usr/bin/env python3
"""Rows of frames from clips (or the picture) for a quick look: strip.py <dir> <out.png> <theme> name [name ...] [--n 4] [--w 300]."""
import glob, os, subprocess, sys, tempfile
a = sys.argv[1:]
n, w = 4, 300
if "--n" in a:
    i = a.index("--n"); n = int(a[i + 1]); del a[i:i + 2]
if "--w" in a:
    i = a.index("--w"); w = int(a[i + 1]); del a[i:i + 2]
d, out, theme, names = a[0], a[1], a[2], a[3:]
rows = []
for name in names:
    mp4 = os.path.join(d, f"{name}-{theme}.mp4")
    png = os.path.join(d, f"{name}-{theme}.png")
    fr = []
    t = tempfile.mkdtemp()
    if os.path.exists(mp4):
        dur = float(subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", mp4], capture_output=True, text=True).stdout)
        for i in range(n):
            f = os.path.join(t, f"{i}.png")
            subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-ss", f"{dur * (i + 0.5) / n:.2f}", "-i", mp4, "-frames:v", "1", "-vf", f"scale={w}:-1", f])
            fr.append(f)
    elif os.path.exists(png):
        fr = [png]
    else:
        continue
    rows += ["-label", name]
    rows += [x for f in fr[:1] for x in [f]]
    for f in fr[1:]:
        rows += ["-label", "", f]
subprocess.check_call(["montage", "-background", "#444", "-fill", "white", "-pointsize", "12", "-tile", f"{n}x", "-geometry", f"{w}x+3+3", *rows, out])
