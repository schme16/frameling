#!/usr/bin/env python3
"""The native panels (Colours, Tool options, Layers) against the Electron app's, side by side: Electron on the left, native on the right.

    python3 scripts/native/panels-ab.py [outDir]

Each panel is shot in both ways of laying out the right side (tabs, and Properties with the rail) and in both themes, in each app, on a
hidden X display of its own (never the desktop someone is using). The same drawing is open in both and the same size window. The right
column is cropped from each and put side by side with a label over each, in `outDir` (default brand/ab/native-panels-1), with a note
for each picture in notes.txt. Needs `npm run build` (the Electron side reads dist/), `cargo build -p fl-app` in native/, ImageMagick
and Python with PIL.
"""
import json, os, subprocess, sys, tempfile
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
OUT = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, 'brand', 'ab', 'native-panels-1')
DOC = os.path.join(NATIVE, 'goldens', 'render', 'docs', 'folder-nested.frameling')
W, H = 1400, 900
XVFB = ['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24']
CROP = (1000, 40, 1400, 892)

PANELS = {'colors': 'Colours', 'tool-options': 'Tool options', 'layers': 'Layers'}
STYLES = {'tabs': 'tabs', 'inspector': 'Properties'}

NOTES = {
    'colors': 'the fill and outline boxes, what each is made of, the picker (square, hue, opacity, hex), swatches, recent colours and the eyedropper button',
    'tool-options': 'the brush: the sample line, size, and More brush options (smoothing, pressure, pointy ends, the stabilizer); the brush library and tips are greyed until the brush work',
    'layers': 'the layers and folders with their eye, lock and onion skin buttons, drag to reorder, and the picked layer\'s see-through and blend',
}


def electron_steps(style, panel):
    steps = [
        {'eval': f"__framelingIo.openPath({json.dumps(DOC)})"},
        {'wait': 1500},
        # Every variant shares one profile, so the layout one left behind is put back first.
        {'eval': "__frameling.dock.resetLayout(); true"},
        {'wait': 400},
        {'eval': f"window.__frameling.prefs.set({{rightSide:{json.dumps(style)}}})"},
        {'wait': 900},
        {'eval': "__frameling.dock.resetLayout(); true"},
        {'wait': 600},
    ]
    if style == 'tabs':
        steps.append({'eval': f"__frameling.showPanel({json.dumps(panel)})"})
    elif panel == 'layers':
        steps.append({'eval': "[...document.querySelectorAll('button')].find((b) => /^Layers/.test((b.textContent || '').trim()) && b.getBoundingClientRect().left > 1200).click()"})
    steps.append({'wait': 1200})
    return steps


def shoot_electron(work, theme):
    variants, files = [], []
    for style in STYLES:
        for panel in PANELS:
            name = f'e-{panel}-{style}-{theme}'
            f = os.path.join(work, name + '.json')
            json.dump(electron_steps(style, panel), open(f, 'w'))
            variants.append(f'{name}:cosy:{theme}:{f}')
    env = dict(os.environ, SHOT_SHOW='1', SHOT_W=str(W), SHOT_H=str(H))
    subprocess.run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', work] + variants, cwd=ROOT, env=env, capture_output=True, text=True, timeout=600)


def shoot_native(work, theme):
    for style in STYLES:
        for panel in PANELS:
            name = f'n-{panel}-{style}-{theme}'
            steps = os.path.join(work, name + '.sh')
            click = 'click 1357 130\npause 1\n' if style == 'inspector' and panel == 'layers' else ''
            open(steps, 'w').write(f'pause 2\n{click}move 700 450\npause 1\nshot {name}\n')
            env = dict(os.environ, OUT=work, SETTLE='2', FRAMELING_THEME=theme, RIGHT_SIDE=style, FRAMELING_DOCK_DEMO=('front-' + panel) if style == 'tabs' else '', SIZE=f'{W}x{H}')
            subprocess.run([os.path.join(NATIVE, 'scripts', 'capture-side.sh'), steps, DOC], cwd=NATIVE, env=env, capture_output=True, text=True, timeout=180)


def compose(work, theme):
    font = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf', 15) if os.path.exists('/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf') else ImageFont.load_default()
    notes = []
    for style, style_word in STYLES.items():
        for panel, word in PANELS.items():
            e, n = os.path.join(work, f'e-{panel}-{style}-{theme}.png'), os.path.join(work, f'n-{panel}-{style}-{theme}.png')
            if not (os.path.exists(e) and os.path.exists(n)):
                print('missing', e if not os.path.exists(e) else n)
                continue
            a, b = Image.open(e).convert('RGB').crop(CROP), Image.open(n).convert('RGB').crop(CROP)
            gap, head = 12, 28
            out = Image.new('RGB', (a.width + b.width + gap, a.height + head), (128, 128, 128))
            d = ImageDraw.Draw(out)
            d.text((8, 5), 'Electron', fill=(255, 255, 255), font=font)
            d.text((a.width + gap + 8, 5), 'Native', fill=(255, 255, 255), font=font)
            out.paste(a, (0, head))
            out.paste(b, (a.width + gap, head))
            name = f'{panel}-{style}-{theme}.png'
            out.save(os.path.join(OUT, name))
            notes.append(f'{name}: {word} in the {style_word} layout, {theme} theme; {NOTES[panel]}.')
    return notes


def main():
    os.makedirs(OUT, exist_ok=True)
    notes = []
    for theme in ('dark', 'light'):
        with tempfile.TemporaryDirectory() as work:
            shoot_electron(work, theme)
            shoot_native(work, theme)
            notes += compose(work, theme)
    open(os.path.join(OUT, 'notes.txt'), 'w').write('Electron on the left, native on the right, the right column of a 1400 x 900 window, cosy look.\n\n' + '\n'.join(notes) + '\n')
    print('\n'.join(notes))


if __name__ == '__main__':
    main()
