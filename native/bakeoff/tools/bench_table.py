#!/usr/bin/env python3
import json, glob, os
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'out')
rows = []
def get(d, k):
    return d.get(k) if isinstance(d.get(k), dict) and 'median_ms' in d[k] else None
def f(x): return '-' if not x else f"{x['median_ms']:.1f} / {x['p95_ms']:.1f}"
order = ['tiny-skia','tiny-skia-linear','vello_cpu-1t','vello_cpu','vello_cpu-f32','vello','vello-msaa16','vello_hybrid','skia-cpu','skia-cpu-f16','skia-ganesh','skia-ganesh-msaa4','skia-graphite','femtovg','cairo']
print('| Engine | Full frame | Pan | Pan, scene kept | One stroke added (kept picture) |')
print('|---|---|---|---|---|')
for run in order:
    main = glob.glob(f'{OUT}/bench-{run}/bench-*.json'); 
    mj = [m for m in main if 'samples' not in m]; sj = [m for m in main if 'samples' in m]
    if not mj: continue
    m = json.load(open(mj[0])); s = json.load(open(sj[0])) if sj else {}
    print(f"| {run} | {f(get(m,'full_frame'))} | {f(get(m,'pan'))} | {f(get(s,'pan_retained'))} | {f(get(m,'add_one_cached'))} |")
c = json.load(open(f'{OUT}/canvas2d/bench-canvas2d.json'))
print(f"| Chromium Canvas2D, card, frame to frame | {f(c['full_frame_raf'])} | {f(c['pan_raf'])} | - | (not measurable, see report) |")
print(f"| Chromium Canvas2D, with a 1 px readback each frame (it falls back to software) | {f(c['full_frame'])} | {f(c['pan'])} | - | - |")
