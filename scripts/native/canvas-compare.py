#!/usr/bin/env python3
"""The native canvas against the Electron app's canvas, on the same file, side by side.

    python3 scripts/native/canvas-compare.py [variant ...]

For each variant it opens the file in the Electron app (scripts/shoot.cjs, built `dist/`), finds how big its canvas area is, opens the
same file in the native app with a window that size, and puts the two pictures side by side with their difference, in
native/target/canvas-compare/. Everything runs inside xvfb, never on the desktop. Needs `npm run build` (or a `dist/`), `cargo build -p fl-app`
in native/, and ImageMagick's `montage`.

A variant is name=frame:onion:turn:flip, e.g. `onion=7:1:0:0` (the seventh frame, onion skin on, no turn). With none given it does a few.
"""
import json, os, re, subprocess, sys, tempfile
from PIL import Image, ImageChops

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
OUT = os.path.join(NATIVE, 'target', 'canvas-compare')
DOC = os.path.join(NATIVE, 'goldens', 'render', 'docs', 'kitchen-sink-no-effects.frameling')
XVFB = ['xvfb-run', '-a', '-s', '-screen 0 1600x1000x24']

DEFAULTS = ['fit=1:0:0:0', 'later-frame=7:0:0:0', 'onion=7:1:0:0', 'turned=1:0:30:0', 'turned-flipped=7:1:30:1']


def electron(name, frame, onion, turn, flip):
    steps = [
        {'eval': f"__framelingIo.openPath({json.dumps(DOC)})"},
        {'wait': 1500},
        {'eval': f"__frameling.store().setUi({{ frame: {frame - 1} }})"},
    ]
    if onion:
        steps.append({'eval': "__frameling.store().setUi((ui) => ({ onion: { ...ui.onion, enabled: true } }))"})
    for _ in range(round(turn / 15)):
        steps.append({'eval': "__frameling.run('view.turnRight')"})
    if flip:
        steps.append({'eval': "__frameling.run('view.flip')"})
    steps += [
        {'wait': 800},
        {'eval': "console.error('RECT ' + JSON.stringify(document.querySelector('.cv-root').getBoundingClientRect()) + ' VIEW ' + JSON.stringify((({zoom,panX,panY}) => ({zoom,panX,panY}))(__frameling.store().get().ui)))"},
        {'wait': 300},
    ]
    with tempfile.NamedTemporaryFile('w', suffix='.json', delete=False) as f:
        json.dump(steps, f)
    env = dict(os.environ, SHOT_SHOW='1', SHOT_LOG='1', SHOT_W='1400', SHOT_H='900')
    p = subprocess.run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', OUT, f'{name}-electron:cosy:dark:{f.name}'], cwd=ROOT, env=env, capture_output=True, text=True, timeout=240)
    os.unlink(f.name)
    m = re.search(r'LOG RECT (\{.*?\}) VIEW (\{.*?\})', p.stdout + p.stderr)
    if not m:
        sys.exit(f'{name}: the Electron app did not report its canvas\n{p.stdout[-800:]}{p.stderr[-800:]}')
    rect, view = json.loads(m.group(1)), json.loads(m.group(2))
    img = Image.open(os.path.join(OUT, f'{name}-electron.png')).convert('RGB')
    x, y, w, h = round(rect['x']), round(rect['y']), round(rect['width']), round(rect['height'])
    img.crop((x, y, x + w, y + h)).save(os.path.join(OUT, f'{name}-electron.png'))
    return (w, h), view


def native(name, size, frame, onion, turn, flip):
    out = os.path.join(OUT, f'{name}-native.png')
    args = [os.path.join(NATIVE, 'target', 'debug', 'frameling'), DOC, '--shot', out, '--size', f'{size[0]}x{size[1]}', '--frame', str(frame)]
    if onion:
        args.append('--onion')
    if turn:
        args += ['--turn', str(turn)]
    if flip:
        args.append('--flip')
    p = subprocess.run(XVFB + args, capture_output=True, text=True, timeout=120)
    m = re.search(r'wrote .*\((\d+x\d+)\) on (.*)', p.stdout + p.stderr)
    return m.group(2) if m else (p.stdout + p.stderr)[-400:]


def compare(name):
    a = Image.open(os.path.join(OUT, f'{name}-electron.png')).convert('RGB')
    b = Image.open(os.path.join(OUT, f'{name}-native.png')).convert('RGB')
    if a.size != b.size:
        return f'sizes differ: {a.size} and {b.size}'
    d = ImageChops.difference(a, b)
    px = list(d.getdata())
    worst = [max(p) for p in px]
    mean = sum(sum(p) for p in px) / (3 * len(px))
    beyond = sum(1 for w in worst if w > 24) / len(px)
    # What differs, made easy to see: the difference brightened, with identical pixels black.
    d.point(lambda v: min(255, v * 4)).save(os.path.join(OUT, f'{name}-diff.png'))
    subprocess.run(['montage', os.path.join(OUT, f'{name}-electron.png'), os.path.join(OUT, f'{name}-native.png'), os.path.join(OUT, f'{name}-diff.png'),
                    '-tile', '1x3', '-geometry', '+4+4', '-background', '#444', os.path.join(OUT, f'{name}-side-by-side.png')], check=True)
    return f'mean difference {mean:.2f} of 255, largest {max(worst)}, {beyond * 100:.2f}% of pixels differ by more than 24'


def main():
    os.makedirs(OUT, exist_ok=True)
    for v in (sys.argv[1:] or DEFAULTS):
        name, spec = v.split('=')
        frame, onion, turn, flip = (int(float(x)) for x in spec.split(':'))
        size, view = electron(name, frame, onion, turn, flip)
        got = native(name, size, frame, onion, turn, flip)
        print(f'{name}: canvas {size[0]}x{size[1]}, Electron view {view}, native {got}\n  {compare(name)}')


main()
