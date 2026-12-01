#!/usr/bin/env python3
"""Alt on a painting tool, Electron left and native right, in both themes: an Alt click on a pixel layer picks the colour under the pointer
(the tool comes back by itself), an Alt drag turns the page, and neither paints.

    python3 scripts/native/alt-pick-ab.py <outDir> [dark|light ...]

Runs inside xvfb on screens of its own, never on the desktop. Needs `npm run build`, `cargo build -p fl-app` in native/, xdotool, ImageMagick's
`import` and Pillow.
"""
import json, os, subprocess, sys, tempfile, time
from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
BIN = os.environ.get('BIN', os.path.join(ROOT, 'native', 'target', 'debug', 'frameling'))
DOC = os.path.join(ROOT, 'native', 'goldens', 'render', 'docs', 'pixel-size-3.frameling')
W, H = 1400, 900
# The red square in the second row of the picture: the page's left edge and the zoom say where it is on screen (the page is 16 squares wide).
CELL = "(() => { const { ui, doc } = __frameling.store().get(); const r = document.querySelector('.cv-root').getBoundingClientRect(); const k = ui.zoom * doc.width / 16; return [r.left + ui.panX + 5.5 * k, r.top + ui.panY + 3.5 * k]; })()"
WORK = tempfile.mkdtemp(prefix='alt-pick-')


def run(cmd, env=None, timeout=120):
    return subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=timeout)


def electron(theme, steps, name):
    with tempfile.NamedTemporaryFile('w', suffix='.json', delete=False, dir=WORK) as f:
        json.dump([{'eval': f"__framelingIo.openPath({json.dumps(DOC)})"}, {'wait': 1500}, {'eval': "__frameling.store().setUi({ tool: 'pencil' })"}, {'wait': 600}] + steps, f)
    env = dict(os.environ, SHOT_SHOW='1', SHOT_W=str(W), SHOT_H=str(H))
    run(['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24', 'npx', 'electron', 'scripts/shoot.cjs', WORK, f'{name}:cosy:{theme}:{f.name}'], env=env, timeout=400).stdout
    return {n: Image.open(os.path.join(WORK, n + '.png')).convert('RGB') for n in [s['shot'] for s in steps if 'shot' in s]}


def native(theme, steps):
    """steps: ('move'|'altclick'|'altdrag'|'key'|'shot', arg)."""
    for attempt in range(3):
        disp = next(f':{n}' for n in range(300, 400) if not os.path.exists(f'/tmp/.X11-unix/X{n}') and not os.path.exists(f'/tmp/.X{n}-lock'))
        xv = subprocess.Popen(['Xvfb', disp, '-screen', '0', f'{W}x{H}x24', '-nolisten', 'tcp'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(0.6)
        cfg = tempfile.mkdtemp(dir=WORK)
        json.dump({'theme': theme, 'look': 'cosy', 'showWelcome': False}, open(os.path.join(cfg, 'shell.json'), 'w'))
        env = dict(os.environ, DISPLAY=disp, FRAMELING_CONFIG_DIR=cfg, FRAMELING_WINDOW=f'{W}x{H}', WGPU_BACKEND='vulkan')
        app = subprocess.Popen([BIN, DOC], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        shots = {}
        try:
            win = ''
            for _ in range(80):
                win = run(['xdotool', 'search', '--name', 'Frameling$'], env=env).stdout.split('\n')[0]
                if win:
                    break
                time.sleep(0.25)
            run(['xdotool', 'windowmove', win, '0', '0'], env=env)
            run(['xdotool', 'windowsize', win, str(W), str(H)], env=env)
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
                if verb == 'key':
                    run(['xdotool', 'windowfocus', '--sync', win], env=env)
                    run(['xdotool', 'key', '--clearmodifiers', arg], env=env)
                    time.sleep(0.5)
                elif verb == 'altclick':
                    run(['xdotool', 'mousemove', str(arg[0]), str(arg[1])], env=env)
                    time.sleep(0.2)
                    # Held a good while: the app reads the keys once a frame, and a loaded machine's frames are slow.
                    run(['xdotool', 'keydown', 'alt', 'mousedown', '1', 'sleep', '0.7', 'mouseup', '1', 'sleep', '0.7', 'keyup', 'alt'], env=env)
                    time.sleep(0.8)
                elif verb == 'click':
                    run(['xdotool', 'mousemove', str(arg[0]), str(arg[1])], env=env)
                    time.sleep(0.2)
                    run(['xdotool', 'click', '1'], env=env)
                    time.sleep(0.6)
                elif verb == 'altdrag':
                    run(['xdotool', 'mousemove', str(arg[0][0]), str(arg[0][1])], env=env)
                    time.sleep(0.2)
                    run(['xdotool', 'keydown', 'alt', 'mousedown', '1'], env=env)
                    for (x, y) in arg[1:]:
                        run(['xdotool', 'mousemove', str(x), str(y)], env=env)
                        time.sleep(0.08)
                    run(['xdotool', 'mouseup', '1', 'keyup', 'alt'], env=env)
                    time.sleep(0.5)
                elif verb == 'shot':
                    f = os.path.join(WORK, f'native-{arg}.png')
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
    sys.exit('the native window stayed black')


def font(size):
    for f in ['/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf', '/usr/share/fonts/TTF/DejaVuSans-Bold.ttf']:
        if os.path.exists(f):
            return ImageFont.truetype(f, size)
    return ImageFont.load_default()


def side_by_side(out, left, right, caption, box_l, box_r):
    a, b = left.crop(box_l), right.crop(box_r)
    scale = 860 / max(a.width, b.width)
    a, b = a.resize((round(a.width * scale), round(a.height * scale)), Image.LANCZOS), b.resize((round(b.width * scale), round(b.height * scale)), Image.LANCZOS)
    gap, top = 12, 62
    img = Image.new('RGB', (a.width + b.width + gap * 3, max(a.height, b.height) + top + gap), (38, 38, 44))
    d = ImageDraw.Draw(img)
    d.text((gap, 10), caption, fill=(235, 235, 240), font=font(16))
    img.paste(a, (gap, top))
    img.paste(b, (a.width + gap * 2, top))
    d.text((gap, top - 20), 'Electron', fill=(255, 220, 90), font=font(13))
    d.text((a.width + gap * 2, top - 20), 'Native', fill=(255, 220, 90), font=font(13))
    img.save(out)
    print('wrote', out)


def main():
    out = os.path.abspath(sys.argv[1])
    themes = [t for t in sys.argv[2:] if t in ('dark', 'light')] or ['dark', 'light']
    os.makedirs(out, exist_ok=True)
    for t in themes:
        # A blue square of the picture in each app (Electron's page sits lower and wider than native's).
        el = electron(t, [{'wait': 1500}, {'clickAt': CELL, 'mods': ['alt']}, {'wait': 400}, {'shot': 'after'}], f'alt-{t}')
        na = native(t, [('key', 'p'), ('click', (1358, 830)), ('click', (1070, 879)), ('altclick', (495, 200)), ('shot', 'after')])
        side_by_side(os.path.join(out, f'alt-pick-{t}-side-by-side.png'), el['after'], na['after'], f'Alt + click with the Pencil on a pixel layer picks the red square under it, and paints nothing ({t})', (0, 0, W, H), (0, 0, W, H))


if __name__ == '__main__':
    try:
        main()
    finally:
        import shutil
        shutil.rmtree(WORK, ignore_errors=True)
