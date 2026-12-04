#!/usr/bin/env python3
"""Numbers: how far each engine is from Chromium Canvas2D and from the 8x supersampled truth, per scene, plus per blend mode."""
import json, os, sys
import numpy as np
from PIL import Image
sys.path.insert(0, os.path.dirname(__file__))
HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, '..', 'out')
ENG = ['tiny-skia', 'tiny-skia-linearlight', 'vello_cpu', 'vello_cpu-1t', 'vello_cpu-f32', 'vello', 'vello-msaa16', 'vello_hybrid', 'skia-cpu', 'skia-cpu-f16-linear', 'skia-ganesh', 'skia-ganesh-msaa4', 'skia-graphite', 'femtovg', 'cairo']
SCENES = ['seams', 'freehand', 'hairlines', 'precision', 'gradients', 'blends', 'compose', 'layers', 'fillrules', 'images', 'mesh', 'clipping']
def folder(e):
    run = {'tiny-skia-linearlight': 'tiny-skia-linear', 'skia-cpu-f16-linear': 'skia-cpu-f16'}.get(e, e)
    return os.path.join(OUT, f'quality-{run}', e)
def load(e, s):
    p = os.path.join(OUT, 'canvas2d', s + '.png') if e == 'canvas2d' else os.path.join(folder(e), s + '.png')
    return np.asarray(Image.open(p).convert('RGB'), dtype=np.int16) if os.path.exists(p) else None
def stat(a, b):
    if a is None or b is None or a.shape != b.shape: return None
    d = np.abs(a - b)
    return {'mae': round(float(d.mean()), 3), 'over8': round(float((d.max(axis=2) > 8).mean() * 100), 2), 'max': int(d.max())}
res = {'vs_canvas2d': {}, 'vs_truth': {}, 'blend_modes': {}}
from_names = ['normal','multiply','screen','overlay','darken','lighten','color-dodge','color-burn','hard-light','soft-light','difference','exclusion','hue','saturation','color','luminosity']
for s in SCENES:
    c2d = load('canvas2d', s); tr = load('truth-8x', s)
    for e in ENG:
        im = load(e, s)
        res['vs_canvas2d'].setdefault(s, {})[e] = stat(c2d, im)
        res['vs_truth'].setdefault(s, {})[e] = stat(tr, im)
    res['vs_truth'][s]['canvas2d'] = stat(tr, c2d)
c2d = load('canvas2d', 'blends')
for e in ENG:
    im = load(e, 'blends')
    if im is None: continue
    row = {}
    for k, n in enumerate(from_names):
        x, y = (k % 4) * 120, (k // 4) * 90
        row[n] = round(float(np.abs(c2d[y:y+90, x:x+120] - im[y:y+90, x:x+120]).mean()), 2)
    res['blend_modes'][e] = row
json.dump(res, open(os.path.join(OUT, 'diff-table.json'), 'w'), indent=1)
def show(title, key):
    print('\n' + title)
    print('%-22s' % 'engine' + ''.join('%10s' % s[:9] for s in SCENES))
    for e in ENG + (['canvas2d'] if key == 'vs_truth' else []):
        print('%-22s' % e + ''.join('%10s' % ('-' if not res[key][s].get(e) else '%.2f' % res[key][s][e]['mae']) for s in SCENES))
show('Mean abs difference (0-255) from Chromium Canvas2D', 'vs_canvas2d')
show('Mean abs difference (0-255) from the 8x supersampled truth', 'vs_truth')
print('\nBlend mode, mean abs diff from Canvas2D per mode')
print('%-22s' % 'engine' + ''.join('%7s' % n[:6] for n in from_names))
for e, r in res['blend_modes'].items():
    print('%-22s' % e + ''.join('%7.2f' % r[n] for n in from_names))
