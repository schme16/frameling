#!/usr/bin/env python3
"""What phase 4a left over, Electron on the left and native on the right, in both themes: the shell pieces (the reason a greyed row gives,
the blur behind the palette and the question sheet, the More fold, the Menus page, the textures round the page) and the canvas ones
(rulers and guides, grids, the pixel grid, tile mode, the camera's pasteboard, the scene around an open symbol, artboards and their
onion skin, the turn chip).

    python3 scripts/native/left-ab.py <outDir> [dark|light ...] [--only a,b,c]

Everything runs inside xvfb on screens of its own, never on the desktop. Needs `npm run build`, `cargo build -p fl-app` in native/,
xdotool, and Pillow. Each picture is the part of each app that matters, cropped, with a caption.
"""
import json, os, re, shutil, subprocess, sys, tempfile, time, zipfile
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
BIN = os.environ.get('BIN', os.path.join(NATIVE, 'target', 'debug', 'frameling'))
GOLD = os.path.join(NATIVE, 'goldens')
W, H = 1400, 900
XVFB = ['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24']
WORK = tempfile.mkdtemp(prefix='left-ab-')


def doc_with(src, name, patch):
    """A copy of a golden drawing with its doc.json changed by `patch(doc)`."""
    out = os.path.join(WORK, name + '.frameling')
    with zipfile.ZipFile(src) as zin, zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as zout:
        for item in zin.infolist():
            data = zin.read(item.filename)
            if item.filename == 'doc.json':
                d = json.loads(data)
                patch(d)
                data = json.dumps(d).encode()
            zout.writestr(item, data)
    return out


SINK = os.path.join(GOLD, 'render', 'docs', 'kitchen-sink-no-effects.frameling')
GUIDED = doc_with(SINK, 'guided', lambda d: d.update(guides=[{'id': 'g1', 'axis': 'x', 'at': 300}, {'id': 'g2', 'axis': 'x', 'at': 700}, {'id': 'g3', 'axis': 'y', 'at': 120}]))
PIXELS = os.path.join(GOLD, 'render', 'docs', 'pixel-size-3.frameling')
CAMERA = os.path.join(GOLD, 'render', 'docs', 'camera-pan.frameling')
SYMBOL = os.path.join(GOLD, 'render', 'docs', 'symbol-static.frameling')
BOARDS = os.path.join(GOLD, 'file', 'variation-vector.frameling')


def own_instance_ids(d):
    # The golden drawing gives every instance the same id; opening one for editing needs each to be its own.
    for dr in d.get('drawings', {}).values():
        for i, sh in enumerate(dr.get('shapes', [])):
            if sh.get('type') == 'instance':
                sh['id'] = f'inst-{chr(97 + i)}'


SYMBOL_IDS = doc_with(SYMBOL, 'symbol-ids', own_instance_ids)


def three_boards():
    """A drawing of three artboards of its own, a different picture on each, with the middle one open (so there is one either side)."""
    def sq(i, x, y, w, h, fill):
        return {'id': f's{i}', 'type': 'path', 'paths': [{'closed': True, 'points': [{'x': x, 'y': y}, {'x': x + w, 'y': y}, {'x': x + w, 'y': y + h}, {'x': x, 'y': y + h}]}], 'fill': fill, 'stroke': None, 'opacity': 1}

    def layer(i, did):
        return {'id': f'l{i}', 'name': f'Shot {i}', 'kind': 'vector', 'visible': True, 'locked': False, 'opacity': 1, 'cels': [{'id': f'c{i}', 'start': 0, 'length': 2, 'drawingId': did}]}

    drawings = {
        'dA': {'id': 'dA', 'kind': 'vector', 'shapes': [sq(1, 20, 20, 60, 60, '#e5484d')]},
        'dB': {'id': 'dB', 'kind': 'vector', 'shapes': [sq(2, 70, 30, 70, 50, '#3e63dd')]},
        'dC': {'id': 'dC', 'kind': 'vector', 'shapes': [sq(3, 120, 15, 60, 70, '#30a46c')]},
    }

    def content(i, did):
        return {'width': 200, 'height': 100, 'background': '#fffaf0', 'length': 2, 'fps': 12, 'layers': [layer(i, did)], 'clips': [], 'markers': []}

    return {'format': 'frameling', 'version': 5, 'lineage': True, 'id': 'd_boards', 'name': 'Shots', 'width': 200, 'height': 100, 'fps': 12, 'length': 2, 'animated': True, 'background': '#fffaf0',
            'layers': [layer(2, 'dB')], 'drawings': drawings, 'clips': [], 'markers': [], 'swatches': [], 'activeArtboard': 'b',
            'artboards': [{'id': 'a', 'name': 'One', 'x': 0, 'y': 0, 'content': content(1, 'dA')}, {'id': 'b', 'name': 'Two', 'x': 260, 'y': 0}, {'id': 'c', 'name': 'Three', 'x': 520, 'y': 0, 'content': content(3, 'dC')}]}


def three_boards_file(name):
    out = os.path.join(WORK, name + '.frameling')
    with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as z:
        z.writestr('manifest.json', json.dumps({'format': 'frameling', 'version': 5, 'app': 'left-ab', 'created': '2026-12-01T00:00:00.000Z', 'name': 'Shots'}))
        z.writestr('doc.json', json.dumps(three_boards()))
    return out


ONION_BOARDS = three_boards_file('onion-boards')


def run(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


# ---------------------------------------------------------------- the two apps

def electron(name, theme, steps, path=None, size=(W, H)):
    """Runs the Electron app through `steps` (with the file open first when given); returns the picture and what the steps logged."""
    st = []
    if path:
        st += [{'eval': f"__framelingIo.openPath({json.dumps(path)})"}, {'wait': 1800}]
    st += steps
    f = os.path.join(WORK, f'{name}-steps.json')
    json.dump(st, open(f, 'w'))
    out = os.path.join(WORK, 'shots')
    os.makedirs(out, exist_ok=True)
    env = dict(os.environ, SHOT_SHOW='1', SHOT_LOG='1', SHOT_W=str(size[0]), SHOT_H=str(size[1]))
    p = run(XVFB + ['npx', 'electron', 'scripts/shoot.cjs', out, f'{name}:cosy:{theme}:{f}'], cwd=ROOT, env=env, timeout=240)
    log = p.stdout + p.stderr
    img = os.path.join(out, f'{name}.png')
    if not os.path.exists(img):
        sys.exit(f'{name}: Electron made no picture\n{log[-1200:]}')
    return Image.open(img).convert('RGB'), log


def log_json(log, tag):
    m = re.search(rf'LOG {tag} (\{{.*?\}}|\[.*?\])\s*$', log, re.M)
    return json.loads(m.group(1)) if m else None


def native_shot(name, theme, path, args=(), size=(W, H), view=None, config=None):
    """The native window's picture (`--shot`), and the canvas box in it."""
    out = os.path.join(WORK, f'{name}-native.png')
    cfg = tempfile.mkdtemp(dir=WORK)
    if view:
        json.dump(view, open(os.path.join(cfg, 'view.json'), 'w'))
    if config:
        json.dump(config, open(os.path.join(cfg, 'shell.json'), 'w'))
    env = dict(os.environ, FRAMELING_CONFIG_DIR=cfg)
    cmd = [BIN] + ([path] if path else []) + ['--shot', out, '--size', f'{size[0]}x{size[1]}'] + ([] if config else ['--theme', theme]) + list(args)
    p = run(XVFB + cmd, env=env, timeout=180)
    m = re.search(r'canvas (\d+),(\d+),(\d+),(\d+)\)', p.stdout + p.stderr)
    if not os.path.exists(out):
        sys.exit(f'{name}: native made no picture\n{(p.stdout + p.stderr)[-800:]}')
    return Image.open(out).convert('RGB'), tuple(int(x) for x in m.groups()) if m else None


def native_xdo(name, theme, steps, path=None, size=(W, H), config=None):
    """Drives the native window with xdotool on a screen of its own: `steps` are (verb, args) pairs, 'shot' takes the picture. A window that
    stays black (the first one on a fresh screen sometimes does) is started again, as native/scripts/capture.sh does."""
    shell = {'theme': theme, 'look': 'cosy', 'showWelcome': False}
    shell.update(config or {})
    for attempt in range(3):
        disp = None
        for n in range(300, 400):
            if not os.path.exists(f'/tmp/.X11-unix/X{n}') and not os.path.exists(f'/tmp/.X{n}-lock'):
                disp = f':{n}'
                break
        xv = subprocess.Popen(['Xvfb', disp, '-screen', '0', f'{size[0]}x{size[1]}x24', '-nolisten', 'tcp'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(0.6)
        cfg = tempfile.mkdtemp(dir=WORK)
        json.dump(shell, open(os.path.join(cfg, 'shell.json'), 'w'))
        env = dict(os.environ, DISPLAY=disp, FRAMELING_CONFIG_DIR=cfg, FRAMELING_WINDOW=f'{size[0]}x{size[1]}', WGPU_BACKEND='vulkan')
        app = subprocess.Popen([BIN] + ([path] if path else []), env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        shots = {}
        try:
            win = ''
            for _ in range(80):
                win = run(['xdotool', 'search', '--name', 'Frameling$'], env=env).stdout.split('\n')[0]
                if win:
                    break
                time.sleep(0.25)
            run(['xdotool', 'windowmove', win, '0', '0'], env=env)
            run(['xdotool', 'windowsize', win, str(size[0]), str(size[1])], env=env)
            black = True
            for _ in range(40):
                v = run(['import', '-window', 'root', '-colorspace', 'gray', '-format', '%[fx:maxima]', 'info:'], env=env).stdout.strip()
                if v and float(v) > 0:
                    black = False
                    break
                time.sleep(0.25)
            if black:
                continue
            time.sleep(2.0)
            for verb, arg in steps:
                if verb == 'move':
                    run(['xdotool', 'mousemove', str(arg[0]), str(arg[1])], env=env)
                    time.sleep(0.2)
                elif verb == 'click':
                    run(['xdotool', 'mousemove', str(arg[0]), str(arg[1])], env=env)
                    time.sleep(0.15)
                    run(['xdotool', 'click', '1'], env=env)
                    time.sleep(0.35)
                elif verb == 'key':
                    run(['xdotool', 'windowfocus', '--sync', win], env=env)
                    run(['xdotool', 'key', '--clearmodifiers', arg], env=env)
                    time.sleep(0.5)
                elif verb == 'pause':
                    time.sleep(arg)
                elif verb == 'shot':
                    f = os.path.join(WORK, f'{name}-{arg}-native.png')
                    run(['import', '-window', 'root', f], env=env)
                    shots[arg] = Image.open(f).convert('RGB')
            return shots
        finally:
            app.terminate()
            xv.terminate()
            try:
                app.wait(5)
                xv.wait(5)
            except Exception:
                pass
    sys.exit(f'{name}: the native window stayed black')


# ---------------------------------------------------------------- putting them together

FONT = None


def font(size):
    global FONT
    for f in ['/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf', '/usr/share/fonts/TTF/DejaVuSans-Bold.ttf']:
        if os.path.exists(f):
            return ImageFont.truetype(f, size)
    return ImageFont.load_default()


def side_by_side(out, left, right, caption, box_l=None, box_r=None):
    """Electron left, native right, each cropped to its box, a caption over them."""
    a = left.crop(box_l) if box_l else left
    b = right.crop(box_r) if box_r else right
    h = max(a.height, b.height)
    gap, top = 12, 44
    img = Image.new('RGB', (a.width + b.width + gap * 3, h + top + gap), (38, 38, 44))
    d = ImageDraw.Draw(img)
    d.text((gap, 10), caption, fill=(235, 235, 240), font=font(16))
    d.text((gap, top - 18), '', fill=(0, 0, 0))
    img.paste(a, (gap, top))
    img.paste(b, (a.width + gap * 2, top))
    d.text((gap + 6, top + 4), 'Electron', fill=(255, 220, 90), font=font(13))
    d.text((a.width + gap * 2 + 6, top + 4), 'Native', fill=(255, 220, 90), font=font(13))
    img.save(out)
    print('wrote', out)


def box(r):
    x, y, w, h = r
    return (x, y, x + w, y + h)


CANVAS_RECT = ("(() => { const b = document.querySelector('.cv-root').getBoundingClientRect(); console.error('LOG CANVAS ' + JSON.stringify([Math.round(b.x), Math.round(b.y), Math.round(b.width), Math.round(b.height)])); })()")
SETTLE = {'wait': 900}


def canvas_piece(out, name, theme, caption, path, e_steps, n_args=(), view=None, config=None, crop_to=None):
    """A canvas picture in both apps: the canvas area of each, same file, same commands."""
    steps = list(e_steps) + [SETTLE, {'eval': CANVAS_RECT}, {'wait': 200}]
    el, log = electron(name, theme, steps, path)
    rect = log_json(log, 'CANVAS')
    na, nrect = native_shot(name, theme, path, n_args, view=view, config=config)
    side_by_side(os.path.join(out, f'{name}-{theme}.png'), el, na, f'{caption}  ({theme})', box(rect) if rect else None, box(nrect) if nrect else None)


def run_cmds(*ids):
    return [{'eval': f"__frameling.run({json.dumps(i)})"} for i in ids]


def hover_clip(out, theme):
    """A short clip (H.264) of the pointer going diagonally from a submenu's row to its box across the rows below it: the submenu waits
    for a pointer on its way in instead of closing under it. Each app on a screen of its own, filmed with ffmpeg, driven with xdotool."""
    dur = 6.0
    crop = '620:560:200:0'
    clips = {}

    def free():
        for n in range(300, 400):
            if not os.path.exists(f'/tmp/.X11-unix/X{n}') and not os.path.exists(f'/tmp/.X{n}-lock'):
                return f':{n}'

    def film(label, start_app, dy):
        disp = free()
        xv = subprocess.Popen(['Xvfb', disp, '-screen', '0', f'{W}x{H}x24', '-nolisten', 'tcp'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(0.6)
        env = dict(os.environ, DISPLAY=disp)
        app = start_app(disp)
        mp4 = os.path.join(WORK, f'hover-{label}.mp4')
        try:
            for _ in range(60):
                time.sleep(1)
                v = run(['import', '-window', 'root', '-colorspace', 'gray', '-format', '%[fx:maxima]', 'info:'], env=env).stdout.strip()
                if v and float(v) > 0 and (label == 'native' or os.path.exists(os.path.join(WORK, 'electron-ready'))):
                    break
            time.sleep(1.5)
            ff = subprocess.Popen(['ffmpeg', '-y', '-loglevel', 'error', '-f', 'x11grab', '-framerate', '30', '-video_size', f'{W}x{H}', '-i', disp, '-t', str(dur), '-vf', f'crop={crop}', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', mp4], env=env)
            t0 = time.time()

            def at(t):
                time.sleep(max(0, t0 + t - time.time()))

            def mv(x, y):
                subprocess.run(['xdotool', 'mousemove', str(int(x)), str(int(y + dy))], env=env)

            at(0.6)
            mv(253, 22)
            subprocess.run(['xdotool', 'click', '1'], env=env)
            at(1.4)
            mv(300, 355)
            at(2.2)
            # Diagonally from the Panels row, down across two rows and into the submenu's box.
            steps = 36
            for i in range(steps + 1):
                f = i / steps
                mv(300 + 360 * f, 355 + 80 * f)
                time.sleep(0.03)
            at(5.8)
            ff.wait(timeout=20)
        finally:
            app.terminate()
            xv.terminate()
            try:
                app.wait(5)
                xv.wait(5)
            except Exception:
                pass
        return mp4

    cfg = tempfile.mkdtemp(dir=WORK)
    json.dump({'theme': theme, 'look': 'cosy', 'showWelcome': False}, open(os.path.join(cfg, 'shell.json'), 'w'))

    def native_app(disp):
        env = dict(os.environ, DISPLAY=disp, FRAMELING_CONFIG_DIR=cfg, FRAMELING_WINDOW=f'{W}x{H}', WGPU_BACKEND='vulkan')
        a = subprocess.Popen([BIN, SINK], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        env2 = dict(os.environ, DISPLAY=disp)
        for _ in range(80):
            win = run(['xdotool', 'search', '--name', 'Frameling$'], env=env2).stdout.split('\n')[0]
            if win:
                run(['xdotool', 'windowmove', win, '0', '0'], env=env2)
                run(['xdotool', 'windowsize', win, str(W), str(H)], env=env2)
                break
            time.sleep(0.25)
        return a

    def electron_app(disp):
        steps = [{'eval': f"__framelingIo.openPath({json.dumps(SINK)})"}, {'wait': 1800}, {'eval': "console.error('LOG READY')"}, {'wait': 600000}]
        f = os.path.join(WORK, 'hover-steps.json')
        json.dump(steps, open(f, 'w'))
        env = dict(os.environ, DISPLAY=disp, SHOT_SHOW='1', SHOT_LOG='1', SHOT_W=str(W), SHOT_H=str(H))
        lg = open(os.path.join(WORK, 'hover-electron.log'), 'w')
        a = subprocess.Popen(['npx', 'electron', 'scripts/shoot.cjs', os.path.join(WORK, 'hover-shots'), f'hover:cosy:{theme}:{f}'], cwd=ROOT, env=env, stdout=lg, stderr=subprocess.STDOUT, start_new_session=True)
        for _ in range(60):
            time.sleep(1)
            if 'LOG READY' in open(os.path.join(WORK, 'hover-electron.log')).read():
                open(os.path.join(WORK, 'electron-ready'), 'w').close()
                break
        return a

    for label, starter, dy in (('electron', electron_app, 23), ('native', native_app, 0)):
        clips[label] = film(label, starter, dy)
    f = font(14)
    final = os.path.join(out, f'hover-intent-{theme}.mp4')
    font_file = '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf'
    vf = (f"[0:v]drawtext=fontfile={font_file}:text='Electron':x=10:y=8:fontsize=16:fontcolor=#ffdc5a[a];"
          f"[1:v]drawtext=fontfile={font_file}:text='Native':x=10:y=8:fontsize=16:fontcolor=#ffdc5a[b];[a][b]hstack=inputs=2[v]")
    subprocess.run(['ffmpeg', '-y', '-loglevel', 'error', '-i', clips['electron'], '-i', clips['native'], '-filter_complex', vf, '-map', '[v]', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', final], check=True)
    print('wrote', final)


def pieces(out, theme):
    only = os.environ.get('ONLY')
    want = (lambda n: not only or n in only.split(','))

    if want('rulers-guides'):
        canvas_piece(out, 'rulers-guides', theme, 'Rulers, with guides dragged out of them', GUIDED, run_cmds('view.rulers'), ['--run', 'view.rulers'])
    if want('grids'):
        canvas_piece(out, 'grids', theme, 'Square grid over the page', SINK, run_cmds('view.gridSquare'), ['--run', 'view.gridSquare'])
        canvas_piece(out, 'grid-iso', theme, 'Isometric grid over the page', SINK, run_cmds('view.gridIso'), ['--run', 'view.gridIso'])
    if want('pixel-grid'):
        canvas_piece(out, 'pixel-grid', theme, 'The pixel grid on a pixel layer, zoomed in', PIXELS, [{'eval': "__frameling.store().setUi({ zoom: 6 })"}], ['--zoom', '6'])
    if want('tile-mode'):
        canvas_piece(out, 'tile-mode', theme, 'Tile mode: a copy on every side, the real page framed', SINK, run_cmds('tiles.tileMode'), ['--run', 'tiles.tileMode'])
    if want('pasteboard'):
        canvas_piece(out, 'pasteboard', theme, 'A camera: what lies off the page, faded outside the camera\'s view', CAMERA, [{'eval': "__frameling.store().setUi({ frame: 1 })"}], ['--frame', '2'])
    if want('edit-symbol'):
        canvas_piece(out, 'edit-symbol', theme, 'Inside a symbol: the scene around it, dimmed', SYMBOL_IDS,
                     [{'eval': "__frameling.store().setUi({ selection: ['inst-a'] })"}, {'eval': "__frameling.run('symbols.edit')"}], ['--edit-symbol', 'sym:inst-a'])
    if want('artboards'):
        canvas_piece(out, 'artboards', theme, 'Several artboards: all of them at once, each with its name', ONION_BOARDS, [], [])
        canvas_piece(out, 'onion-boards', theme, 'Onion skin showing the boards either side', ONION_BOARDS, run_cmds('view.zoom100', 'timeline.onionBoards'), ['--run', 'view.zoom100', '--run', 'timeline.onionBoards'])
    if want('turn-chip'):
        canvas_piece(out, 'turn-chip', theme, 'The note while the view is turned', SINK, run_cmds('view.turnRight', 'view.turnRight'), ['--turn', '30'])
    if want('textures'):
        t = 'strawberry-night' if theme == 'dark' else 'strawberry'
        key = 'darkTheme' if theme == 'dark' else 'lightTheme'
        canvas_piece(out, 'textures', theme, f'The theme\'s texture round the page ({t})', SINK, [{'eval': f"__frameling.prefs.set({{ {key}: '{t}' }})"}, {'wait': 700}], config={'theme': theme, key: t, 'showWelcome': False}, n_args=[])

    # The shell.
    if want('hover-intent'):
        hover_clip(out, theme)
    if want('palette-blur'):
        el, _ = electron('palette-blur', theme, [{'key': 'k', 'mods': ['control']}, {'wait': 700}], SINK)
        shots = native_xdo('palette-blur', theme, [('key', 'ctrl+k'), ('pause', 1.0), ('shot', 'a')], SINK)
        side_by_side(os.path.join(out, f'palette-blur-{theme}.png'), el, shots['a'], f'The blur behind the command palette  ({theme})', (150, 0, 1250, 620), (150, 0, 1250, 620))
    if want('question-blur'):
        el, _ = electron('question-blur', theme, [{'eval': "void __frameling.choices.ask('draw.heldFrame'); true"}, {'wait': 800}], SINK)
        na, _ = native_shot('question-blur', theme, SINK, ['--ask', 'draw.heldFrame'])
        side_by_side(os.path.join(out, f'question-blur-{theme}.png'), el, na, f'The blur behind a question  ({theme})', (150, 100, 1250, 700), (150, 100, 1250, 700))
    if want('menus-page'):
        el, _ = electron('menus-page', theme, [{'eval': "__frameling.overlays.openPrefs('menus')"}, {'wait': 900}], SINK)
        na, _ = native_shot('menus-page', theme, SINK, ['--prefs', 'menus'])
        side_by_side(os.path.join(out, f'menus-page-{theme}.png'), el, na, f'Preferences > Menus  ({theme})', (180, 100, 1240, 800), (180, 100, 1240, 800))
    if want('reason'):
        # The Edit menu with the pointer resting on a greyed row (Undo, on a drawing with nothing to undo).
        open_edit = {'eval': "document.querySelectorAll('.ui-menubar > .ui-menu-wrap > .ui-menu-top')[1].click(); true"}
        probe = {'eval': "(() => { const r = document.querySelector('[data-command=\"edit.undo\"]').getBoundingClientRect(); console.error('LOG ROW ' + JSON.stringify([Math.round(r.x + r.width / 2), Math.round(r.y + r.height / 2)])); })()"}
        _, log = electron('reason-probe', theme, [open_edit, {'wait': 400}, probe, {'wait': 200}], SINK)
        row = log_json(log, 'ROW') or [260, 60]
        el, _ = electron('reason', theme, [open_edit, {'wait': 400}, {'move': row}, {'wait': 1400}], SINK)
        shots = native_xdo('reason', theme, [('click', (204, 22)), ('move', (260, 70)), ('pause', 1.8), ('shot', 'a')], SINK)
        side_by_side(os.path.join(out, f'reason-{theme}.png'), el, shots['a'], f'A greyed row says what would turn it on  ({theme})', (0, 0, 700, 330), (0, 0, 700, 330))
    if want('more-fold'):
        more = {'eval': "document.querySelector('.ui-menu-more > .ui-menu-top').click(); true"}
        el, _ = electron('more-fold', theme, [more, {'wait': 600}], SINK, size=(760, 500))
        shots = native_xdo('more-fold', theme, [('pause', 0.5), ('click', (655, 22)), ('pause', 0.6), ('shot', 'a')], SINK, size=(760, 500))
        side_by_side(os.path.join(out, f'more-fold-{theme}.png'), el, shots['a'], f'The menu bar when it is too narrow: the rest fold into More  ({theme})', (0, 0, 760, 330), (0, 0, 760, 330))


def main():
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    out = os.path.abspath(args[0]) if args else os.path.join(ROOT, 'brand', 'ab', 'native-4a-left')
    themes = [t for t in args[1:] if t in ('dark', 'light')] or ['dark', 'light']
    if '--only' in sys.argv:
        os.environ['ONLY'] = sys.argv[sys.argv.index('--only') + 1]
    os.makedirs(out, exist_ok=True)
    try:
        for t in themes:
            pieces(out, t)
    finally:
        shutil.rmtree(WORK, ignore_errors=True)


main()
