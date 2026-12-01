#!/usr/bin/env python3
"""Shoots one entry and lays out frames of its clip (or the picture) as one sheet for a quick look: peek.py name [theme] [frames]."""
import glob, os, subprocess, sys, tempfile
HERE = os.path.dirname(os.path.abspath(__file__))
name = sys.argv[1]
theme = sys.argv[2] if len(sys.argv) > 2 else "dark"
n = int(sys.argv[3]) if len(sys.argv) > 3 else 8
out = f"/tmp/claude-1000/peek/{name}"
os.makedirs(out, exist_ok=True)
r = subprocess.run([sys.executable, os.path.join(HERE, "shoot.py"), "--only", name, "--theme", theme, "--out", out, "--jobs", "1"], capture_output=True, text=True)
print(r.stdout.strip().splitlines()[-3:])
mp4 = os.path.join(out, f"{name}-{theme}.mp4")
sheet = os.path.join(out, "sheet.png")
if os.path.exists(mp4):
    d = tempfile.mkdtemp()
    dur = float(subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", mp4], capture_output=True, text=True).stdout)
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", mp4, "-vf", f"fps={n/dur:.3f},scale=400:-1", os.path.join(d, "f%02d.png")])
    fr = sorted(glob.glob(os.path.join(d, "f*.png")))[:n]
    subprocess.check_call(["montage", "-background", "#444", "-tile", "4x", "-geometry", "+3+3", *fr, sheet])
    print("duration", dur)
else:
    subprocess.check_call(["cp", os.path.join(out, f"{name}-{theme}.png"), sheet])
print(sheet)
