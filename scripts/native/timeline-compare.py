#!/usr/bin/env python3
"""The native timeline against the Electron app's, same file, same frame, same size, side by side.

    python3 scripts/native/timeline-compare.py [variant ...]

A variant is name=file:frame:theme:open[:clean], e.g. `sink-dark=kitchen-sink-no-effects:7:dark:0` (open 1 opens every layer's property rows; clean
uses the clean look).
For each it opens the file in the Electron app (scripts/shoot.cjs, built `dist/`), finds how big its Timeline panel is, opens the same
file in the native app with a strip that size, crops both to the panel and puts them one above the other (Electron, then native) in
native/target/timeline-compare/. Everything runs inside xvfb, never on the desktop. Needs `npm run build`, `cargo build -p fl-app` in
native/, and ImageMagick's `montage`.
"""
import json, os, re, subprocess, sys, tempfile
from PIL import Image

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
OUT = os.path.join(NATIVE, 'target', 'timeline-compare')
DOCS = os.path.join(NATIVE, 'goldens', 'render', 'docs')
XVFB = ['xvfb-run', '-a', '-s', '-screen 0 1600x1000x24']

DEFAULTS = ['sink-dark=kitchen-sink-no-effects:7:dark:0', 'sink-light=kitchen-sink-no-effects:7:light:0', 'tween-dark=tween-classic:5:dark:1', 'tween-light=tween-classic:5:light:1']


def electron(name, doc, frame, theme, open_all, clean):
    steps = [
        {'eval': f"__framelingIo.openPath({json.dumps(os.path.join(DOCS, doc + '.frameling'))})"},
        {'wait': 1500},
        {'eval': f"__frameling.store().setUi({{ frame: {frame - 1} }})"},
    ]
    if clean:
        steps.append({'eval': "__frameling.run('view.cleanTimeline')"})
    if open_all:
        steps.append({'eval': "document.querySelectorAll('.tl-twisty[aria-expanded=false]').forEach((b) => b.click())"})
    steps += [
        {'wait': 800},
        {'eval': "console.error('RECT ' + JSON.stringify(document.querySelector('.tl-root').getBoundingClientRect()))"},
        {'wait': 300},
    ]
    with tempfile.NamedTemporaryFile('w', suffix='.json', delete=False) as f:
        json.dump(steps, f)
    env = dict(os.environ, SHOT_SHOW='1', SHOT_LOG='1', SHOT_W='1400', SHOT_H='900')
    p = subprocess.run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', OUT, f'{name}-electron:cosy:{theme}:{f.name}'], cwd=ROOT, env=env, capture_output=True, text=True, timeout=240)
    os.unlink(f.name)
    m = re.search(r'LOG RECT (\{.*?\})', p.stdout + p.stderr)
    if not m:
        sys.exit(f'{name}: the Electron app did not report its timeline\n{p.stdout[-800:]}{p.stderr[-800:]}')
    rect = json.loads(m.group(1))
    img = Image.open(os.path.join(OUT, f'{name}-electron.png')).convert('RGB')
    x, y, w, h = round(rect['x']), round(rect['y']), round(rect['width']), round(rect['height'])
    img.crop((x, y, x + w, y + h)).save(os.path.join(OUT, f'{name}-electron.png'))
    return w, h


def native(name, doc, size, frame, theme, open_all, clean):
    w, h = size
    out = os.path.join(OUT, f'{name}-native.png')
    win_h = h + 300
    args = [os.path.join(NATIVE, 'target', 'debug', 'frameling'), os.path.join(DOCS, doc + '.frameling'), '--shot', out, '--size', f'{w}x{win_h}', '--frame', str(frame), '--theme', theme, '--timeline-h', str(h)]
    if open_all:
        args.append('--open-all')
    if clean:
        args.append('--clean')
    p = subprocess.run(XVFB + args, capture_output=True, text=True, timeout=120)
    if not os.path.exists(out):
        sys.exit((p.stdout + p.stderr)[-600:])
    img = Image.open(out).convert('RGB')
    iw, ih = img.size
    img.crop((0, ih - h, iw, ih)).save(out)


def main():
    os.makedirs(OUT, exist_ok=True)
    for v in (sys.argv[1:] or DEFAULTS):
        name, spec = v.split('=')
        doc, frame, theme, open_all, *rest = spec.split(':')
        clean = bool(rest and rest[0] == 'clean')
        size = electron(name, doc, int(frame), theme, int(open_all), clean)
        native(name, doc, size, int(frame), theme, int(open_all), clean)
        subprocess.run(['montage', os.path.join(OUT, f'{name}-electron.png'), os.path.join(OUT, f'{name}-native.png'), '-tile', '1x2', '-geometry', '+0+6', '-background', '#555', os.path.join(OUT, f'{name}-side-by-side.png')], check=True)
        print(f'{name}: panel {size[0]}x{size[1]}')


main()
