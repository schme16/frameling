#!/usr/bin/env python3
"""The native look fixes of 2026-12-02, three across: today's Electron app, the native app before the fixes, the native app after.

    python3 scripts/native/look-fixes-2-ab.py <outDir> --before <frameling binary> [--after <binary>] [--only a,b] [--themes dark,light] [--raw]

Each case is one screen: the sprite "Change how this sprite is built" window, Check my pen with Quill, the Export window (a sprite
sheet of three artboards), Quill's house on the Room tab, the Mirror drawing control, and the Streaming page's OBS rows. Every shot runs on a
hidden X display of its own (never the desktop someone is using), 1400 x 900, the cosy look, with a throwaway settings folder. `--raw`
keeps the uncropped shots too. Needs `npm run build` (Electron reads dist/), a native build for each side, and Python with PIL.
"""
import json, os, subprocess, sys, tempfile, shutil
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
W, H = 1400, 900
XVFB = ['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24']


def arg(name, default=None):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default


OUT = os.path.abspath(sys.argv[1])
BEFORE = arg('--before')
AFTER = arg('--after', os.path.join(NATIVE, 'target', 'debug', 'frameling'))
ONLY = set(arg('--only', '').split(',')) - {''}
THEMES = arg('--themes', 'dark,light').split(',')
RAW = '--raw' in sys.argv
WORK = tempfile.mkdtemp(prefix='nlf2-ab-')
DOCS = os.path.join(WORK, 'docs')
subprocess.run([sys.executable, os.path.join(NATIVE, 'help-media', 'make-docs.py'), DOCS], check=True, capture_output=True)
HERO = os.path.join(WORK, 'hero.frameling')
subprocess.run([sys.executable, os.path.join(NATIVE, 'scripts', 'artboards-doc.py'), HERO], check=True, capture_output=True)

# name: (document, Electron steps after the drawing is open, native flags, native env, [Electron crop, native crop] or one crop for both, light too)
CASES = {
    'change-way': dict(
        doc='hero-sprites', template='hero-sprites', js="__frameling.run('pixel.changeWay'); true", flags=['--run', 'pixel.changeWay'],
        crop=(230, 100, 1170, 800), themes=('dark', 'light')),
    'pen-check': dict(
        doc='bouncing-ball', template='bouncing-ball', js="__frameling.run('pen.check'); true", flags=['--run', 'pen.check'],
        crop=(230, 40, 1170, 880), themes=('dark', 'light')),
    'export': dict(
        file=HERO, js=None, flags=['--show', 'export:sheet:json'], crop=(160, 20, 1240, 880), themes=('dark', 'light')),
    'quill-room': dict(
        doc='bouncing-ball', template='bouncing-ball', js="__frameling.showPanel('quill-pet'); true", flags=[], live='pause 3\nclick 1358 385\npause 2\nmove 5 5\npause 1\n',
        crop=(1000, 40, 1400, 560), themes=('dark',)),
    'mirror': dict(
        doc='bouncing-ball', template='bouncing-ball', js="(() => { const b = [...document.querySelectorAll('button, summary, [role=button]')].find((e) => /More brush options/.test(e.textContent)); b && b.click(); return new Promise((r) => setTimeout(() => { const l = [...document.querySelectorAll('*')].reverse().find((e) => e.children.length === 0 && /^Mirror drawing$/.test(e.textContent.trim())); l && l.scrollIntoView({ block: 'center' }); r(true); }, 500)); })()", flags=[], live='pause 3\nclick 1100 499\npause 1\nmove 1180 600\nxdotool click --repeat 8 --delay 80 5\npause 1\nmove 5 5\npause 1\n',
        crop=(1000, 40, 1400, 880), themes=('dark',)),
    'obs': dict(
        doc='bouncing-ball', template='bouncing-ball', js=None, flags=['--prefs', 'streaming'], crop=(300, 100, 1100, 800), themes=('dark',), electron=False,
        live='pause 3\nclick 1085 669\npause 1\nmove 900 500\nxdotool click --repeat 6 --delay 80 5\npause 1\nmove 5 5\npause 1\n'),
}


def config(theme, extra=None):
    d = tempfile.mkdtemp(dir=WORK, prefix='cfg-')
    c = {'theme': theme, 'look': 'cosy', 'showWelcome': False, 'firstDrawn': True, 'onboarded': True}
    c.update(extra or {})
    json.dump(c, open(os.path.join(d, 'shell.json'), 'w'))
    return d


def doc_path(c):
    return c['file'] if 'file' in c else os.path.join(DOCS, c['doc'] + '.frameling')


def shoot_native_live(binary, tag, name, c, theme):
    """A window that only opens with --show: the live app on its own display, filmed with import (native/scripts/capture.sh)."""
    steps = os.path.join(WORK, f'{tag}-{name}-{theme}.sh')
    open(steps, 'w').write(c.get('live', 'pause 3\nmove 5 5\npause 1\n').replace('SHOT', f'shot {tag}-{name}-{theme}') if 'SHOT' in c.get('live', '') else c.get('live', 'pause 3\nmove 5 5\npause 1\n') + f'shot {tag}-{name}-{theme}\n')
    env = dict(os.environ, OUT=WORK, SETTLE='2', FRAMELING_THEME=theme, FRAMELING_CONFIG_DIR=config(theme, c.get('config')), FRAMELING_ELECTRON_DIR=os.path.join(WORK, 'no-electron'), SIZE=f'{W}x{H}', BIN=binary, FRAMELING_AUDIO='null')
    env.pop('FRAMELING_INGEST_KEY', None)
    subprocess.run([os.path.join(NATIVE, 'scripts', 'capture.sh'), steps, doc_path(c)] + c['flags'], cwd=NATIVE, env=env, capture_output=True, text=True, timeout=240)
    return os.path.join(WORK, f'{tag}-{name}-{theme}.png')


def shoot_native(binary, tag, name, c, theme):
    if '--show' in c['flags'] or 'live' in c:
        return shoot_native_live(binary, tag, name, c, theme)
    out = os.path.join(WORK, f'{tag}-{name}-{theme}.png')
    env = dict(os.environ, FRAMELING_CONFIG_DIR=config(theme, c.get('config')), FRAMELING_AUDIO='null', FRAMELING_NO_SOUND='1', FRAMELING_NO_HELLO='1')
    env.pop('FRAMELING_INGEST_KEY', None)
    r = subprocess.run(XVFB + [binary, doc_path(c), '--shot', out, '--size', f'{W}x{H}', '--theme', theme] + c['flags'], cwd=NATIVE, env=env, capture_output=True, text=True, timeout=240)
    if not os.path.exists(out):
        print('no native picture', tag, name, theme, r.stdout[-300:], r.stderr[-300:])
    return out


def electron_steps(c):
    if 'template' in c:
        open_doc = {'eval': f"__frameling.template({json.dumps(c['template'])}); true"}
    else:
        open_doc = {'eval': f"__framelingIo.openPath({json.dumps(c['file'])})"}
    steps = [{'eval': "__frameling.prefs.set({showWelcome:false, firstDrawn:true}); true"}, {'key': 'Escape'}, {'wait': 600}, open_doc, {'wait': 1800}]
    if 'file' in c and c['flags'][-1].startswith('export'):
        # The sprite sheet card, then Any engine (JSON).
        steps += [{'eval': "__frameling.run('file.export'); true"}, {'wait': 1200},
                  {'eval': "(() => { const find = () => [...document.querySelectorAll('.ex-card')].find((b) => b.querySelector('.ex-card-title').textContent.trim().startsWith('Sprite sheet')); if (!find()) document.querySelector('.ex-more')?.click(); return new Promise((r) => setTimeout(() => { find()?.click(); r(true); }, 200)); })()"}, {'wait': 600},
                  {'eval': "document.querySelector('[data-testid=\"export.engine.json\"]')?.click(); true"}, {'wait': 500}, {'move': [700, 5]}, {'wait': 300}]
    elif c.get('js'):
        steps += [{'eval': c['js']}, {'wait': 1400}, {'move': [700, 5]}, {'wait': 300}]
    elif c['flags'][:1] == ['--prefs']:
        steps += [{'eval': "__frameling.run('prefs.open'); true"}, {'wait': 900}]
    return steps


def shoot_electron(name, c, theme):
    f = os.path.join(WORK, f'e-{name}-{theme}.json')
    json.dump(electron_steps(c), open(f, 'w'))
    env = dict(os.environ, SHOT_SHOW='1', SHOT_W=str(W), SHOT_H=str(H))
    subprocess.run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', WORK, f'e-{name}-{theme}:cosy:{theme}:{f}'], cwd=ROOT, env=env, capture_output=True, text=True, timeout=300)
    return os.path.join(WORK, f'e-{name}-{theme}.png')


def label_font():
    fp = '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf'
    return ImageFont.truetype(fp, 15) if os.path.exists(fp) else ImageFont.load_default()


def compose(parts, dest):
    ims = [(label, Image.open(p).convert('RGB')) for label, p in parts if p and os.path.exists(p)]
    gap, head = 12, 28
    out = Image.new('RGB', (sum(i.width for _, i in ims) + gap * (len(ims) - 1), max(i.height for _, i in ims) + head), (128, 128, 128))
    d = ImageDraw.Draw(out)
    f = label_font()
    x = 0
    for label, im in ims:
        d.text((x + 8, 5), label, fill=(255, 255, 255), font=f)
        out.paste(im, (x, head))
        x += im.width + gap
    out.save(dest)


def main():
    os.makedirs(OUT, exist_ok=True)
    for name, c in CASES.items():
        if ONLY and name not in ONLY:
            continue
        for theme in THEMES:
            if theme not in c['themes']:
                continue
            e = shoot_electron(name, c, theme) if c.get('electron', True) else None
            b = shoot_native(BEFORE, 'before', name, c, theme) if BEFORE else None
            a = shoot_native(AFTER, 'after', name, c, theme)
            box = c['crop']
            parts = []
            for label, p in (("Today's Electron", e), ('Native before', b), ('Native after', a)):
                if p and os.path.exists(p):
                    cut = os.path.join(WORK, f'cut-{name}-{theme}-{label.split()[-1]}.png')
                    Image.open(p).convert('RGB').crop(box).save(cut)
                    parts.append((label, cut))
                    if RAW:
                        shutil.copy(p, os.path.join(OUT, f'raw-{name}-{theme}-{label.split()[-1]}.png'))
            compose(parts, os.path.join(OUT, f'{name}-{theme}.png'))
            print('made', name, theme)
    shutil.rmtree(WORK, ignore_errors=True)


if __name__ == '__main__':
    main()
