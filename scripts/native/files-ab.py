#!/usr/bin/env python3
"""The native file screens against the Electron app's, side by side: Electron on the left, native on the right.

    python3 scripts/native/files-ab.py [outDir] [--only name,name] [--theme dark|light]

Each screen is shot in both apps and both themes on hidden X displays (never the desktop someone is using), 1400 x 900, the cosy look,
with Quill turned on as he is by default. The same recent drawings, kept drawings and left-over work are given to both (made here
with PIL, so the little pictures are the same in both). Pictures go to `outDir` (default brand/ab/native-files-2) with a note for
each in notes.txt. Needs `npm run build` (the Electron side reads dist/), `cargo build -p fl-app` in native/, ImageMagick and PIL.
"""
import base64, io, json, os, subprocess, sys, tempfile, time, zipfile
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
args = [a for a in sys.argv[1:] if not a.startswith('--')]
OUT = os.path.abspath(args[0]) if args else os.path.join(ROOT, 'brand', 'ab', 'native-files-2')
ONLY = None
THEMES = ('dark', 'light')
for i, a in enumerate(sys.argv):
    if a == '--only':
        ONLY = sys.argv[i + 1].split(',')
        args = [x for x in args if x != sys.argv[i + 1]]
        OUT = os.path.abspath(args[0]) if args else OUT
    if a == '--theme':
        THEMES = (sys.argv[i + 1],)
        args = [x for x in args if x != sys.argv[i + 1]]
        OUT = os.path.abspath(args[0]) if args else OUT
W, H = 1400, 900
XVFB = ['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24']
DOC_SRC = os.path.join(NATIVE, 'goldens', 'render', 'docs', 'folder-nested.frameling')

# name: (what the Electron side runs, what the native side is asked to show, the note)
SCREENS = {
    'new-drawing': ("file.new", ['--show', 'new'], 'File > New drawing: the cards, the pixel art starters, the examples and Yours, Pick up where you left off.'),
    'welcome': ("help.welcome", ['--show', 'welcome'], 'The start screen (Help > Welcome, and at every start): the same sheet with its own heading and the Don\'t show this again box.'),
    'new-custom': ("file.newCustom", ['--show', 'custom'], 'File > New drawing, your own size: the form, and Save as a favourite.'),
    'pixel-chooser': ("pixel.new", ['--show', 'pixel'], 'File > New pixel art: the four ways with their little pictures, and the size row.'),
    'open-recent': ("file.openRecent", ['--show', 'recent'], 'File > Open recent with three drawings: the pictures, the times and the buttons.'),
    'open-recent-empty': ("file.openRecent", ['--show', 'recent'], 'File > Open recent with nothing in it: Quill and his line.'),
    'recover': ("file.recover", ['--show', 'recover'], 'File > Recover unsaved work with two kept drawings: their pictures and the pill buttons.'),
    'recover-empty': ("file.recover", ['--show', 'recover'], 'File > Recover unsaved work with nothing kept: Quill and his line.'),
    'unsaved-question': ("saveQuestion", ['--show', 'unsaved', '--dirty'], 'The Save changes? question: Quill, his bubble, the question and the three buttons.'),
    'new-favourites': ("file.new", ['--show', 'new'], 'File > New drawing with two favourites kept: their cards beside Doodle and Square (the heart, the size and what they make).'),
    'new-yours': ("file.openExample", ['--show', 'examples'], 'File > New drawing, Yours tab with two templates and the Import card.'),
    'send-copy-question': ("sendCopyAsk", [DOC_SRC, '--show', 'copy'], 'File > Send a copy on a drawing with undo steps: the question says the real size of each answer.'),
    'welcome-found': ("help.welcome", ['--show', 'welcome'], 'The start screen after a crash: the unsaved-work card comes first.'),
}
EMPTY = {'open-recent-empty', 'recover-empty'}
FAVS = [{'id': 'fa', 'name': 'Film 24 fps', 'spec': {'width': 1920, 'height': 1080, 'fps': 24, 'pixel': False, 'pixelSize': 8, 'animate': True}},
        {'id': 'fb', 'name': 'Tiny sprite', 'spec': {'width': 16, 'height': 16, 'fps': 12, 'pixel': True, 'pixelSize': 8, 'animate': False}}]
# Where the Yours tab sits in the native window once the sheet has scrolled to the examples.
YOURS_CLICK = {'dark': (396, 76), 'light': (396, 76)}


def png(w, h, a, b, label):
    im = Image.new('RGB', (w, h), a)
    d = ImageDraw.Draw(im)
    for y in range(h):
        t = y / h
        d.line([(0, y), (w, y)], fill=tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(3)))
    d.ellipse([w * 0.3, h * 0.25, w * 0.7, h * 0.85], fill=(255, 255, 255))
    d.text((6, 4), label, fill=(30, 30, 40))
    buf = io.BytesIO()
    im.save(buf, 'PNG')
    return buf.getvalue()


def data_url(b):
    return 'data:image/png;base64,' + base64.b64encode(b).decode()


def make_fixture(work):
    """Three recent drawings (real .frameling zips with a preview picture), two kept ones, and some left-over work."""
    docs = os.path.join(work, 'Drawings')
    os.makedirs(docs, exist_ok=True)
    src = zipfile.ZipFile(DOC_SRC)
    fx = {'recent': [], 'kept': [], 'pictures': {}, 'found': None}
    files = {}
    for i, (name, a, b) in enumerate([('Bouncing ball', (250, 238, 214), (240, 200, 120)), ('Flour sack hop', (170, 215, 240), (120, 190, 200)), ('Sprite practice', (200, 190, 245), (140, 120, 220))]):
        pic = png(160, 90, a, b, name)
        path = os.path.join(docs, name + '.frameling')
        with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as z:
            for n in src.namelist():
                z.writestr(n, src.read(n))
            z.writestr('preview.png', pic)
        files[name] = path
        ago = [3600_000, 26 * 3600_000, 5 * 24 * 3600_000][i]
        fx['recent'].append({'path': path, 'name': name, 'agoMs': ago})
        fx['pictures'][path] = data_url(pic)
    for i, (name, a, b) in enumerate([('Blink', (255, 224, 140), (255, 190, 90)), ('Untitled', (230, 230, 240), (180, 180, 210))]):
        pic = png(160, 90, a, b, name)
        fx['kept'].append({'id': f'kept-{i}', 'name': name, 'savedAgoMs': (2 + i * 40) * 3600_000, 'keptAgoMs': (1 + i * 30) * 3600_000, 'thumb': data_url(pic)})
    tpl = os.path.join(work, 'templates')
    os.makedirs(tpl, exist_ok=True)
    fx['templates'] = []
    for tid, name, blurb in [('walk-cycle', 'Walk cycle', 'Eight frames of a walk, ready to colour.'), ('tiny-hero', 'Tiny hero', 'A 16 x 16 hero on a pixel grid.')]:
        path = os.path.join(tpl, tid + '.frameling')
        with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as z:
            for n in src.namelist():
                z.writestr(n, src.read(n))
            z.writestr('template.json', json.dumps({'name': name, 'blurb': blurb, 'kind': 'vector', 'tags': [], 'author': '', 'licence': ''}))
        fx['templates'].append({'id': tid, 'path': path})
    found = os.path.join(docs, 'found.frameling')
    with zipfile.ZipFile(found, 'w', zipfile.ZIP_DEFLATED) as z:
        for n in src.namelist():
            z.writestr(n, src.read(n))
    fx['found'] = {'path': found, 'name': 'Flour sack hop', 'agoMs': 12 * 60_000}
    path = os.path.join(work, 'fixture.json')
    json.dump(dict(fx, found=None), open(path, 'w'))
    json.dump(fx, open(os.path.join(work, 'found.json'), 'w'))
    return path, fx


def native_config(work, fx, empty, found, theme, name_has_favs=False, name_has_yours=False):
    """A settings folder for the native app with the same lists."""
    cfg = os.path.join(work, f'cfg-{theme}-{int(empty)}{int(found)}{int(name_has_favs)}{int(name_has_yours)}')
    os.makedirs(os.path.join(cfg, 'autosave', 'kept'), exist_ok=True)
    now = time.time() * 1000
    if not empty:
        json.dump({'recent': [{'path': r['path'], 'name': r['name'], 'openedAt': now - r['agoMs']} for r in fx['recent']]}, open(os.path.join(cfg, 'files.json'), 'w'))
        for k in fx['kept']:
            json.dump({'id': k['id'], 'name': k['name'], 'filePath': None, 'savedAt': now - k['savedAgoMs'], 'keptAt': now - k['keptAgoMs'], 'thumb': k['thumb']}, open(os.path.join(cfg, 'autosave', 'kept', k['id'] + '.json'), 'w'))
            open(os.path.join(cfg, 'autosave', 'kept', k['id'] + '.frameling'), 'wb').write(open(fx['found']['path'], 'rb').read())
    if name_has_favs:
        json.dump({'favourites': FAVS}, open(os.path.join(cfg, 'newdrawing.json'), 'w'))
    if name_has_yours:
        os.makedirs(os.path.join(cfg, 'library', 'templates'), exist_ok=True)
        for t in fx['templates']:
            open(os.path.join(cfg, 'library', 'templates', t['id'] + '.frameling'), 'wb').write(open(t['path'], 'rb').read())
    if found:
        open(os.path.join(cfg, 'autosave', 'current.frameling'), 'wb').write(open(fx['found']['path'], 'rb').read())
        json.dump({'name': fx['found']['name'], 'filePath': None, 'docId': 'found', 'savedAt': now - fx['found']['agoMs']}, open(os.path.join(cfg, 'autosave', 'current.json'), 'w'))
    return cfg


def electron_steps(cmd, found, favs=False, yours=False):
    if cmd == 'sendCopyAsk':
        steps = [{'eval': "__frameling.prefs.set({showWelcome:false, firstDrawn:true}); true"}, {'key': 'Escape'}, {'wait': 700}, {'key': 'Escape'}, {'wait': 700},
                 {'eval': f"__framelingIo.openPath({json.dumps(DOC_SRC)})"}, {'wait': 1500},
                 {'eval': "__frameling.store().update('Rename', (d) => { d.name = 'Cat walk'; }); true"}, {'wait': 400},
                 {'eval': "__frameling.run('file.sendCopy'); true"}, {'wait': 2500}]
        return steps
    if cmd == 'saveQuestion':
        run = "__frameling.saveQuestion(true); true"
    else:
        run = f"__frameling.run({json.dumps(cmd)}); true"
    # The start screen that opens by itself is put away first, so Quill is free to be on the screen being shot.
    steps = [{'eval': "__frameling.prefs.set({showWelcome:false, firstDrawn:true}); true"}, {'key': 'Escape'}, {'wait': 700}, {'key': 'Escape'}, {'wait': 700}]
    if found:
        steps += [{'eval': "__framelingIo.offerRecovery(); true"}, {'wait': 800}]
    if favs:
        # Kept in the page's own storage, so the page is loaded again to read it.
        steps += [{'eval': f"localStorage.setItem('frameling.newDrawing.v1', {json.dumps(json.dumps({'last': None, 'favourites': FAVS}))}); location.reload(); true"}, {'wait': 2500},
                  {'eval': "__frameling.prefs.set({showWelcome:false, firstDrawn:true}); true"}, {'key': 'Escape'}, {'wait': 700}]
    steps += [{'eval': run}, {'wait': 1800}]
    if cmd == 'file.openExample' and yours:
        steps += [{'eval': "[...document.querySelectorAll('[role=tab]')].find((b) => b.textContent.trim() === 'Yours').click(); true"}, {'wait': 1200}]
    return steps


def shoot_electron(work, theme, fxpath):
    variants = []
    for name, (cmd, _, _) in SCREENS.items():
        if ONLY and name not in ONLY:
            continue
        f = os.path.join(work, f'e-{name}-{theme}.json')
        json.dump(electron_steps(cmd, name == 'welcome-found', name == 'new-favourites', name == 'new-yours'), open(f, 'w'))
        variants.append((name, f'e-{name}-{theme}:cosy:{theme}:{f}'))
    for name, v in variants:
        env = dict(os.environ, SHOT_SHOW='1', SHOT_W=str(W), SHOT_H=str(H), SHOT_STUBS=os.path.join(ROOT, 'scripts', 'native', 'files-ab-stubs.cjs'),
                   FILES_AB_FIXTURE=(os.path.join(work, 'empty.json') if name in EMPTY else os.path.join(work, 'found.json') if name == 'welcome-found' else fxpath))
        subprocess.run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', work, v], cwd=ROOT, env=env, capture_output=True, text=True, timeout=300)


def shoot_native(work, theme, fx):
    for name, (_, show, _) in SCREENS.items():
        if ONLY and name not in ONLY:
            continue
        steps = os.path.join(work, f'n-{name}-{theme}.sh')
        click = f'click {YOURS_CLICK[theme][0]} {YOURS_CLICK[theme][1]}\npause 1.5\n' if name == 'new-yours' else ''
        open(steps, 'w').write(f'pause 2.5\n{click}move 5 5\npause 1\nshot n-{name}-{theme}\n')
        cfg = native_config(work, fx, name in EMPTY, name == 'welcome-found', theme, name == 'new-favourites', name == 'new-yours')
        env = dict(os.environ, OUT=work, SETTLE='2', FRAMELING_THEME=theme, FRAMELING_CONFIG_DIR=cfg, FRAMELING_ELECTRON_DIR=os.path.join(work, 'no-electron'), SIZE=f'{W}x{H}')
        # With the library's start screen off at launch, a window opens on its own only when asked to (--show).
        r = subprocess.run([os.path.join(NATIVE, 'scripts', 'capture.sh'), steps] + show, cwd=NATIVE, env=env, capture_output=True, text=True, timeout=180)
        if r.returncode:
            print('native failed', name, r.stderr[-300:])


def compose(work, theme):
    fp = '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf'
    font = ImageFont.truetype(fp, 15) if os.path.exists(fp) else ImageFont.load_default()
    notes = []
    for name, (_, _, note) in SCREENS.items():
        if ONLY and name not in ONLY:
            continue
        e, n = os.path.join(work, f'e-{name}-{theme}.png'), os.path.join(work, f'n-{name}-{theme}.png')
        if not (os.path.exists(e) and os.path.exists(n)):
            print('missing', e if not os.path.exists(e) else n)
            continue
        a, b = Image.open(e).convert('RGB'), Image.open(n).convert('RGB')
        gap, head = 12, 28
        out = Image.new('RGB', (a.width + b.width + gap, max(a.height, b.height) + head), (128, 128, 128))
        d = ImageDraw.Draw(out)
        d.text((8, 5), 'Electron', fill=(255, 255, 255), font=font)
        d.text((a.width + gap + 8, 5), 'Native', fill=(255, 255, 255), font=font)
        out.paste(a, (0, head))
        out.paste(b, (a.width + gap, head))
        fn = f'{name}-{theme}.png'
        out.save(os.path.join(OUT, fn))
        notes.append(f'{fn}: {note}')
    return notes


def main():
    os.makedirs(OUT, exist_ok=True)
    notes = []
    for theme in THEMES:
        with tempfile.TemporaryDirectory() as work:
            fxpath, fx = make_fixture(work)
            json.dump({'recent': [], 'kept': [], 'pictures': {}, 'found': None}, open(os.path.join(work, 'empty.json'), 'w'))
            shoot_electron(work, theme, fxpath)
            shoot_native(work, theme, fx)
            notes += compose(work, theme)
    nf = os.path.join(OUT, 'notes.txt')
    old = open(nf).read().splitlines() if os.path.exists(nf) else []
    keep = [l for l in old[2:] if l and not any(l.startswith(n.split(':')[0] + ':') for n in notes)]
    open(nf, 'w').write('Electron (today, Quill on) on the left, native on the right, a 1400 x 900 window, cosy look.\n\n' + '\n'.join(sorted(keep + notes)) + '\n')
    print('\n'.join(notes))


if __name__ == '__main__':
    main()
