#!/usr/bin/env python3
"""A clip of the 5,000-stroke pan at the pace each engine really managed (its measured frame times, shown at 60 fps at best).
The pictures come from one engine (they are the same drawing); the pace is each engine's own."""
import json, os, subprocess, sys
from PIL import Image, ImageDraw, ImageFont
HERE = os.path.dirname(os.path.abspath(__file__)); OUT = os.path.join(HERE, '..', 'out')
DEST = os.path.abspath(os.path.join(HERE, '..', '..', '..', 'brand', 'ab', 'engine-bakeoff'))
F = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf', 15)
def samples(eng, key):
    j = json.load(open(f'{OUT}/bench-{eng}/bench-{eng}-samples.json'))
    return j[key]['samples']
c2d = json.load(open(f'{OUT}/canvas2d/bench-canvas2d.json'))['pan_raf']['median_ms']
panels = [
    ('Chromium Canvas2D today', [c2d]),
    ('tiny-skia (CPU, 1 thread)', samples('tiny-skia', 'pan')),
    ('vello_cpu (CPU, 8 threads)', samples('vello_cpu', 'pan')),
    ('vello (GPU), scene kept between frames', samples('vello', 'pan_retained')),
]
N = len(os.listdir(f'{OUT}/frames-graphite'))
frames = [Image.open(f'{OUT}/frames-graphite/f{i:04d}.png').convert('RGB').resize((640, 360)) for i in range(N)]
TICK = 1000 / 60
secs = 8
total = int(secs * 60)
cum = []
for name, s in panels:
    t = 0; k = 0; marks = []
    while t < secs * 1000 + 1000:
        t += max(s[k % len(s)], TICK); marks.append(t); k += 1
    cum.append(marks)
W, H = 640 * 2, 360 * 2 + 0
p = subprocess.Popen(['ffmpeg', '-y', '-loglevel', 'error', '-f', 'image2pipe', '-framerate', '60', '-i', '-', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-crf', '20', '-movflags', '+faststart', os.path.join(DEST, 'stress-pan-pacing.mp4')], stdin=subprocess.PIPE)
for f in range(total):
    t = f * TICK
    im = Image.new('RGB', (W, H))
    d = ImageDraw.Draw(im)
    for k, (name, s) in enumerate(panels):
        shown = sum(1 for m in cum[k] if m <= t)
        sh = sum(s[i % len(s)] for i in range(len(s))) / len(s)
        fr = frames[shown % N].copy()
        x, y = (k % 2) * 640, (k // 2) * 360
        im.paste(fr, (x, y))
        d.rectangle((x, y, x + 640, y + 26), fill=(20, 22, 28))
        d.text((x + 8, y + 4), f'{name}   ~{max(sh, TICK):.0f} ms per frame', fill=(255, 255, 255), font=F)
        d.text((x + 8, y + 334), f'frame {shown}', fill=(20, 22, 28), font=F)
    buf = __import__('io').BytesIO(); im.save(buf, 'PNG'); p.stdin.write(buf.getvalue())
p.stdin.close(); p.wait()
print('ok')
