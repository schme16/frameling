#!/usr/bin/env python3
"""Lists the clips in a folder that do not move (first and last frame the same): a clip of nothing is a picture."""
import glob, os, subprocess, sys, tempfile
d = sys.argv[1]
bad = []
for f in sorted(glob.glob(os.path.join(d, "*-dark.mp4"))):
    t = tempfile.mkdtemp()
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", f, "-vf", "fps=4", os.path.join(t, "f%03d.png")])
    fr = sorted(glob.glob(os.path.join(t, "f*.png")))
    if len(fr) < 3:
        bad.append((os.path.basename(f), "short"))
        continue
    worst = 0
    for other in fr[1:]:
        r = subprocess.run(["compare", "-metric", "AE", "-fuzz", "3%", fr[0], other, "null:"], capture_output=True, text=True)
        try:
            worst = max(worst, int(float(r.stderr.split()[0])))
        except (ValueError, IndexError):
            pass
    if worst < 1500:
        bad.append((os.path.basename(f), f"still ({worst} px differ)"))
for n, why in bad:
    print(n, why)
print(len(bad), "clips that do not move")
