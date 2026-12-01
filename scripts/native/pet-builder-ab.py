#!/usr/bin/env python3
"""Quill's room (with a present on his shelf and news of what he got up to) and the toolbar builder open on the rail, Electron beside
native (Electron left, native right), both themes.

    python3 scripts/native/pet-builder-ab.py [outDir] [name,name]

It reuses scripts/native/commands-ab.py for the windows, the hidden X displays and the side-by-side. Both apps get the same Quill (the same
things you gave him, the same colours, four days since he last saw you); each makes its own crayon present from the same drawing, so the
wobble differs. Needs `npm run build`, `cargo build -p fl-app` in native/, and Python with PIL.
"""
import base64, datetime, importlib.util, io, json, os, subprocess, sys, tempfile, time
from PIL import Image, ImageDraw

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
out_dir = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, 'brand', 'ab', 'native-pet-builder')
sys.argv = [sys.argv[0], out_dir] + sys.argv[2:]
spec = importlib.util.spec_from_file_location('cab', os.path.join(os.path.dirname(__file__), 'commands-ab.py'))
cab = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cab)


def png_url(draw):
    im = Image.new('RGB', (72, 54), (255, 253, 246))
    draw(ImageDraw.Draw(im))
    b = io.BytesIO()
    im.save(b, 'PNG')
    return 'data:image/png;base64,' + base64.b64encode(b.getvalue()).decode()


def stroke(i, pts, colour, size=7):
    return {'id': f's{i}', 'type': 'stroke', 'points': [{'x': x, 'y': y, 'p': 0.6} for x, y in pts], 'brush': {'size': size, 'thinning': 0.1, 'smoothing': 0.3, 'streamline': 0.5, 'taperStart': 0, 'taperEnd': 0, 'capStart': True, 'capEnd': True}, 'color': colour, 'opacity': 1}


def line(a, b, n=14):
    return [(a[0] + (b[0] - a[0]) * i / n, a[1] + (b[1] - a[1]) * i / n) for i in range(n + 1)]


HOUSE = [stroke(1, line((60, 150), (60, 90)) + line((60, 90), (150, 90)) + line((150, 90), (150, 150)) + line((150, 150), (60, 150)), '#3d85c6'),
         stroke(2, line((50, 95), (105, 45)) + line((105, 45), (160, 95)), '#e07a5f'),
         stroke(3, line((95, 150), (95, 115)) + line((95, 115), (115, 115)) + line((115, 115), (115, 150)), '#81b29a')]
HILL = [stroke(1, [(20 + i * 12, 140 - 40 * (1 - ((i - 8) / 8) ** 2)) for i in range(17)], '#81b29a', 9),
        stroke(2, [(150 + 16 * __import__('math').cos(t / 8 * 6.283), 40 + 16 * __import__('math').sin(t / 8 * 6.283)) for t in range(9)], '#f2cc8f', 8)]


def state():
    now = int(time.time() * 1000)
    day = 86400000
    last = (datetime.date.today() - datetime.timedelta(days=4)).isoformat()
    thing = lambda i, name, shapes, d: {'id': f't{i}', 'name': name, 'picture': png_url(d), 'givenAt': now - (4 - i) * day, 'source': {'width': 240, 'height': 180, 'background': '#fffdf6', 'shapes': shapes}}
    return {'metAt': now - 20 * day, 'closeness': 40, 'days': 9, 'lastDay': last, 'colours': ['#e07a5f', '#3d85c6', '#81b29a', '#f2cc8f'], 'seen': [], 'presents': [], 'lastPresentAt': 0,
            'things': [thing(1, 'Little house', HOUSE, lambda d: d.rectangle((20, 24, 52, 46), outline=(61, 133, 198), width=3)), thing(2, 'Sunny hill', HILL, lambda d: d.ellipse((40, 8, 58, 26), outline=(242, 204, 143), width=3))]}


STATE = state()
ELECTRON_PET = ("(async () => { const q = __framelingQuillPet; q.set(%s); await q.present(); q.comeBack(4, 7); __frameling.prefs.set({ showQuill: true }); __frameling.run('quillPet.%s'); return true; })()")

cab.CROPS.clear()
cab.CROPS.update({'quill-room': ((1000, 40, 1400, 892), (1000, 40, 1400, 892)), 'quill-presents': ((1000, 40, 1400, 600), (1000, 40, 1400, 600)), 'tool-builder': ((0, 40, 640, 892), (0, 40, 640, 892))})
cab.SHOTS[:] = [
    ('quill-room', 'stroke-taper.frameling', ELECTRON_PET % (json.dumps(STATE), 'open'), ['--run', 'quillPet.open'],
     "Quill's house on the Room tab, four days after he last saw you: him in his room (window, cushion, desk and bowl), what he says, how close you two are, what he got up to while you were away, and the way to his lessons. He potters between the spots; this is one moment."),
    ('quill-presents', 'stroke-taper.frameling', ELECTRON_PET % (json.dumps(STATE), 'presents'), ['--run', 'quillPet.presents'],
     'The Presents tab: the crayon copy he made of one of the drawings you gave him, from your drawing redrawn with a wobbly hand. Each app made its own, so the wobble differs.'),
    ('tool-builder', 'stroke-taper.frameling', "__frameling.run('view.toolbarBuilder'); true", ['--run', 'view.toolbarBuilder'],
     'View > Change the tools: while it is open the rail wears a gold outline, every divider is a gold +, every group has a name button and a fold button, and the panel beside it has the put-away shelf, sizes and styles.'),
]


def shoot_native(work, theme):
    for name, doc, _js, flags, _note in cab.SHOTS:
        if cab.ONLY and name not in cab.ONLY:
            continue
        cfg = os.path.join(work, f'cfg-{name}')
        os.makedirs(cfg, exist_ok=True)
        json.dump({'showWelcome': False}, open(os.path.join(cfg, 'shell.json'), 'w'))
        if name.startswith('quill'):
            json.dump(STATE, open(os.path.join(cfg, 'quill-pet.json'), 'w'))
        env = dict(os.environ, FRAMELING_CONFIG_DIR=cfg, FRAMELING_PET_LOOK_MS='700')
        binary = os.path.join(cab.NATIVE, 'target', 'debug', 'frameling')
        if name.startswith('quill'):
            # He makes his present while the app is open for a few seconds on its own, then it is put back to four days since he last saw you.
            subprocess.run(['timeout', '12'] + cab.XVFB + [binary, cab.made_doc(doc), '--size', f'{cab.W}x{cab.H}'], cwd=cab.NATIVE, env=env, capture_output=True, text=True)
            made = json.load(open(os.path.join(cfg, 'quill-pet.json')))
            print(name, 'presents made by native:', len(made.get('presents', [])))
            made['lastDay'] = STATE['lastDay']
            made.pop('lately', None)
            json.dump(made, open(os.path.join(cfg, 'quill-pet.json'), 'w'))
        outp = os.path.join(work, f'n-{name}-{theme}.png')
        subprocess.run(cab.XVFB + [binary, cab.made_doc(doc), '--shot', outp, '--size', f'{cab.W}x{cab.H}', '--theme', theme] + flags, cwd=cab.NATIVE, env=dict(env, FRAMELING_PET_LOOK_MS='100000'), capture_output=True, text=True, timeout=180)


cab.shoot_native = shoot_native
if __name__ == '__main__':
    cab.main()
