#!/usr/bin/env python3
"""A brush made from a selection on a pixel layer, then Escape, then a stamp and a drag: today's app beside native, with the exact pixels.

    python3 scripts/native/stamp-deselect-ab.py [outDir] [scenario,scenario]

Scenarios are `<colours>-<escape>[-box]`: `1-esc` (one colour in the picture, Escape before stamping), `2-esc`, `1-none` and `2-none`
(no Escape). With `-box` only a square of pixels is picked, so a stamp that is not let go of is cut off by its edge. Prints each app's 16 x 16 grid after a single stamp and after a drag, and writes a picture of both, dark, into outDir.
Both apps open the same file. Everything runs on hidden X displays of its own, with a throwaway config folder (never the desktop,
never the real settings). Needs `npm run build` (Electron reads dist/), `cargo build -p fl-app` in native/, xdotool, ImageMagick and PIL.
"""
import json, os, shutil, subprocess, sys, tempfile, zipfile
from PIL import Image

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
NATIVE = os.path.join(ROOT, 'native')
OUT = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(ROOT, 'brand', 'ab', 'native-stamp-deselect')
ONLY = sys.argv[2].split(',') if len(sys.argv) > 2 else ['1-esc', '2-esc', '1-none', '2-none']
W, H = 1400, 900
G = 16                   # the picture is G x G art pixels
PS = 24                  # document pixels in one art pixel
SHAPE = ['XXXXX', 'X....', 'XXX..', 'X....', 'X...X']   # a clear top row and no mirror symmetry
AT = (3, 3)              # where the shape sits
STAMP_AT = (10, 3)       # the pointer's pixel for the single stamp
DRAG = ((3, 11), (14, 11))
BOX = ((2, 2), (8, 8))    # the `-box` scenarios pick this square of pixels (both ends in) instead of everything
BOX_STAMP_AT = (6, 3)     # its top row is cut off by the box's top edge
BOX_DRAG = ((3, 6), (14, 6))
INK = (20, 20, 20)
TOP = (30, 90, 220)


def fixture(work, two):
    img = Image.new('RGBA', (G, G), (0, 0, 0, 0))
    for y, row in enumerate(SHAPE):
        for x, c in enumerate(row):
            if c == 'X':
                img.putpixel((AT[0] + x, AT[1] + y), (TOP if two and y == 0 else INK) + (255,))
    png = os.path.join(work, 'p1.png')
    img.save(png)
    doc = {'format': 'frameling', 'version': 5, 'lineage': True, 'id': 'dsd', 'name': 'stamp', 'width': G * PS, 'height': G * PS, 'fps': 12, 'length': 1, 'background': '#ffffff',
           'layers': [{'id': 'lp', 'name': 'px', 'kind': 'pixel', 'pixelSize': PS, 'visible': True, 'locked': False, 'opacity': 1, 'cels': [{'id': 'cp', 'start': 0, 'length': 1, 'drawingId': 'p1'}]}],
           'drawings': {'p1': {'id': 'p1', 'kind': 'pixel', 'width': G, 'height': G, 'pixels': 'pixels/p1.png', 'x': 0, 'y': 0}}, 'clips': [], 'markers': [],
           'swatches': [{'id': 's1', 'name': 'Ink', 'color': '#1d1b26'}]}
    path = os.path.join(work, f'stamp-{int(two) + 1}.frameling')
    with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as z:
        z.writestr('manifest.json', json.dumps({'format': 'frameling', 'version': 5, 'app': 'stamp-deselect', 'created': '2026-12-02T00:00:00.000Z', 'name': 'stamp'}))
        z.writestr('doc.json', json.dumps(doc))
        z.write(png, 'pixels/p1.png')
    return path


def shape_cells(two):
    out = {}
    for y, row in enumerate(SHAPE):
        for x, c in enumerate(row):
            if c == 'X':
                out[(AT[0] + x, AT[1] + y)] = 'B' if two and y == 0 else 'K'
    return out


def classify(rgb, two):
    """What one cell of a picture is: . clear, K ink of the first colour, B the blue, R anything else (what the brush painted)."""
    r, g, b = rgb[:3]
    if (r, g, b) == (255, 255, 255):
        return '.'
    if abs(r - INK[0]) < 12 and abs(g - INK[1]) < 12 and abs(b - INK[2]) < 12:
        return 'K'
    if abs(r - TOP[0]) < 12 and abs(g - TOP[1]) < 12 and abs(b - TOP[2]) < 12:
        return 'B'
    return 'R'


# ---------------------------------------------------------------- today's app

def electron_steps(two, esc, doc, box=False):
    pt = ("((ax, ay) => { const S = __frameling.store().get(); const b = document.querySelector('.cv-layer').getBoundingClientRect(); const l = S.doc.layers.find((x) => x.kind === 'pixel');"
          " const k = l.pixelSize * S.ui.zoom; return [b.x + S.ui.panX + (ax + 0.5) * k, b.y + S.ui.panY + (ay + 0.5) * k]; })")
    dump = ("(() => { const S = __frameling.store().get(); const l = S.doc.layers.find((x) => x.kind === 'pixel'); const rows = Array.from({ length: %d }, () => Array(%d).fill('.'));"
            " for (const c of l.cels) { const dr = S.doc.drawings[c.drawingId]; for (let y = 0; y < dr.height; y++) for (let x = 0; x < dr.width; x++) { const i = (y * dr.width + x) * 4; if (!dr.pixels[i + 3]) continue;"
            " const X = x + (dr.x || 0), Y = y + (dr.y || 0); if (X < 0 || Y < 0 || X >= %d || Y >= %d) continue; const r = dr.pixels[i], g = dr.pixels[i + 1], b = dr.pixels[i + 2];"
            " rows[Y][X] = Math.abs(r - 20) < 12 && Math.abs(g - 20) < 12 && Math.abs(b - 20) < 12 ? 'K' : Math.abs(r - 30) < 12 && Math.abs(g - 90) < 12 && Math.abs(b - 220) < 12 ? 'B' : 'R'; } }"
            " return rows.map((r) => r.join('')); })()") % (G, G, G, G)
    steps = [
        {'eval': f"__framelingIo.openPath({json.dumps(doc)})"}, {'wait': 1500},
        {'eval': "__frameling.dock.resetLayout(); __frameling.run('view.center'); true"}, {'wait': 600},
        {'eval': "__frameling.run('tools.pixel-select'); true"}, {'wait': 300},
    ] + ([{'dragAt': f'[{pt}({BOX[0][0]}, {BOX[0][1]}), {pt}({BOX[1][0]}, {BOX[1][1]})]', 'steps': 6}, {'wait': 300}] if box else [{'eval': "__frameling.run('select.all'); true"}, {'wait': 300}]) + [
        {'eval': "__frameling.run('brush.fromSelection'); true"}, {'wait': 800},
    ]
    if esc:
        steps += [{'key': 'Escape'}, {'wait': 400}]
    steps += [
        {'dump': 'rect', 'expr': f'[{pt}(-0.5, -0.5), {pt}({G - 0.5}, {G - 0.5})]'},
        {'dump': 'state', 'expr': "({ tool: __frameling.store().get().ui.tool, selected: __framelingSelect.count() })"},
        {'eval': "__frameling.store().setUi({ color: '#1d1b26' }); true"},
        {'clickAt': pt + f'({(BOX_STAMP_AT if box else STAMP_AT)[0]}, {(BOX_STAMP_AT if box else STAMP_AT)[1]})'}, {'wait': 400},
        {'dump': 'single', 'expr': dump}, {'shot': 'single'},
        {'dragAt': f'[{pt}({(BOX_DRAG if box else DRAG)[0][0]}, {(BOX_DRAG if box else DRAG)[0][1]}), {pt}({(BOX_DRAG if box else DRAG)[1][0]}, {(BOX_DRAG if box else DRAG)[1][1]})]', 'steps': 8}, {'wait': 400},
        {'dump': 'drag', 'expr': dump}, {'shot': 'drag'},
    ]
    return steps


def run_electron(work, name, two, esc, doc, box=False):
    steps = os.path.join(work, f'e-{name}.json')
    json.dump(electron_steps(two, esc, doc, box), open(steps, 'w'))
    out = os.path.join(work, f'e-{name}')
    env = dict(os.environ, SHOT_SHOW='1', SHOT_W=str(W), SHOT_H=str(H))
    r = subprocess.run(['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24', 'npx', 'electron', 'scripts/shoot.cjs', out, f'e:cosy:dark:{steps}'], cwd=ROOT, env=env, capture_output=True, text=True, timeout=600)
    if r.returncode:
        print(r.stdout[-600:], r.stderr[-600:])
    st = json.load(open(os.path.join(out, 'state.json')))
    (x0, y0), (x1, y1) = json.load(open(os.path.join(out, 'rect.json')))
    return {'rect': (round(x0), round(y0), round(x1), round(y1)), 'state': st, 'single': json.load(open(os.path.join(out, 'single.json'))), 'drag': json.load(open(os.path.join(out, 'drag.json'))),
            'single.png': os.path.join(out, 'single.png'), 'drag.png': os.path.join(out, 'drag.png')}


# ---------------------------------------------------------------- native

NATIVE_SH = r'''#!/bin/bash
set -u
FEED="{feed}"; : > "$FEED"
"{bin}" "{doc}" --cmd-file "$FEED" >/dev/null 2>&1 & APP=$!
for i in $(seq 1 120); do WID=$(xdotool search --onlyvisible --name "Frameling$" 2>/dev/null | head -1); [ -n "$WID" ] && break; sleep 0.25; done
xdotool windowmove "$WID" 0 0 2>/dev/null; xdotool windowfocus "$WID" 2>/dev/null
sleep 3
echo "run view.center" >> "$FEED"; sleep 1
import -window root "{work}/n-{name}-pre.png"
echo "run tools.pixel-select" >> "$FEED"; sleep 0.6
{select}
echo "run brush.fromSelection" >> "$FEED"; sleep 1.2
import -window root "{work}/n-{name}-made.png"
{esc}
sleep 0.6
import -window root "{work}/n-{name}-aftersel.png"
xdotool mousemove {sx} {sy}; sleep 0.2; xdotool click 1; sleep 0.6
import -window root "{work}/n-{name}-single.png"
xdotool mousemove {dx0} {dy0}; sleep 0.2; xdotool mousedown 1
{dragsteps}
xdotool mouseup 1; sleep 0.6
import -window root "{work}/n-{name}-drag.png"
kill $APP 2>/dev/null; wait $APP 2>/dev/null; true
'''


def doc_rect(png):
    """The picture's white page on the screen: its bounding box, from the screenshot."""
    im = Image.open(png).convert('RGB')
    w, h = im.size
    px = im.load()
    xs, ys = [], []
    for y in range(40, h - 40, 2):
        for x in range(60, w - 60, 2):
            if px[x, y] == (255, 255, 255):
                xs.append(x)
                ys.append(y)
    return min(xs), min(ys), max(xs) + 2, max(ys) + 2


def read_grid(png, rect, two):
    im = Image.open(png).convert('RGB')
    x0, y0, x1, y1 = rect
    cw, ch = (x1 - x0) / G, (y1 - y0) / G
    rows = []
    for y in range(G):
        rows.append(''.join(classify(im.getpixel((int(x0 + (x + 0.5) * cw), int(y0 + (y + 0.5) * ch))), two) for x in range(G)))
    return rows


def run_native(work, name, two, esc, doc, box=False):
    def fresh_env(tag):
        # A folder of its own for every launch, so the crash note a killed run leaves is never on screen in the next one.
        cfg = os.path.join(work, f'cfg-{name}-{tag}')
        os.makedirs(cfg, exist_ok=True)
        json.dump({'theme': 'dark', 'look': 'cosy', 'showWelcome': False, 'firstDrawn': True, 'showExplanations': False}, open(os.path.join(cfg, 'shell.json'), 'w'))
        json.dump({'workspace.follow': 'never'}, open(os.path.join(cfg, 'choices.json'), 'w'))
        env = dict(os.environ, FRAMELING_CONFIG_DIR=cfg, FRAMELING_AUDIO='null', FRAMELING_NO_SOUND='1')
        env.pop('FRAMELING_INGEST_KEY', None)
        return env
    binary = os.path.join(NATIVE, 'target', 'debug', 'frameling')
    feed = os.path.join(work, f'feed-{name}.txt')

    def script(sx, sy, d0, d1, box_pts=None):
        n = 10
        steps = '\n'.join(f'xdotool mousemove {d0[0] + (d1[0] - d0[0]) * i // n} {d0[1] + (d1[1] - d0[1]) * i // n}; sleep 0.05' for i in range(1, n + 1))
        if box_pts:
            (bx0, by0), (bx1, by1) = box_pts
            select = f'xdotool mousemove {bx0} {by0}; sleep 0.2; xdotool mousedown 1; ' + '; '.join(f'xdotool mousemove {bx0 + (bx1 - bx0) * i // 6} {by0 + (by1 - by0) * i // 6}; sleep 0.05' for i in range(1, 7)) + '; xdotool mouseup 1; sleep 0.6'
        else:
            select = 'echo "run select.all" >> "$FEED"; sleep 0.6'
        sh = NATIVE_SH.format(select=select, feed=feed, bin=binary, doc=doc, work=work, name=name, esc='xdotool key Escape' if esc else 'true', sx=sx, sy=sy, dx0=d0[0], dy0=d0[1], dragsteps=steps)
        path = os.path.join(work, f'n-{name}.sh')
        open(path, 'w').write(sh)
        os.chmod(path, 0o755)
        return path

    xv = ['xvfb-run', '-a', '-s', f'-screen 0 {W}x{H}x24']
    # A first pass only to find where the page lands, then the real one with the clicks aimed from that.
    subprocess.run(xv + [script(0, 0, (0, 0), (0, 0))], env=fresh_env('a'), capture_output=True, text=True, timeout=300)
    rect = doc_rect(os.path.join(work, f'n-{name}-pre.png'))
    cw, ch = (rect[2] - rect[0]) / G, (rect[3] - rect[1]) / G
    at = lambda ax, ay: (int(rect[0] + (ax + 0.5) * cw), int(rect[1] + (ay + 0.5) * ch))
    stamp_at, drag = (BOX_STAMP_AT, BOX_DRAG) if box else (STAMP_AT, DRAG)
    box_pts = (at(*BOX[0]), at(*BOX[1])) if box else None
    subprocess.run(xv + [script(*at(*stamp_at), at(*drag[0]), at(*drag[1]), box_pts)], env=fresh_env('b'), capture_output=True, text=True, timeout=300)
    rect2 = doc_rect(os.path.join(work, f'n-{name}-pre.png'))
    return {'rect': rect2, 'single': read_grid(os.path.join(work, f'n-{name}-single.png'), rect2, two), 'drag': read_grid(os.path.join(work, f'n-{name}-drag.png'), rect2, two),
            'aftersel.png': os.path.join(work, f'n-{name}-aftersel.png'), 'single.png': os.path.join(work, f'n-{name}-single.png'), 'drag.png': os.path.join(work, f'n-{name}-drag.png')}


def side_by_side(e_png, n_png, rect, out, crop_e=None):
    """Both apps' windows, cropped round the picture and blown up, with a label each."""
    from PIL import ImageDraw, ImageFont
    pad = 12
    a = Image.open(e_png).convert('RGB')
    b = Image.open(n_png).convert('RGB')
    x0, y0, x1, y1 = rect
    box = (x0 - pad, y0 - pad, x1 + pad, y1 + pad)
    b = b.crop(box)
    ex = crop_e or box
    a = a.crop(ex)
    # Both pictures the same height, so a cell is the same size in each.
    hh = 520
    a, b = a.resize((round(a.width * hh / a.height), hh), Image.NEAREST), b.resize((round(b.width * hh / b.height), hh), Image.NEAREST)
    fp = '/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf'
    font = ImageFont.truetype(fp, 16) if os.path.exists(fp) else ImageFont.load_default()
    im = Image.new('RGB', (a.width + b.width + 12, max(a.height, b.height) + 28), (128, 128, 128))
    d = ImageDraw.Draw(im)
    d.text((8, 5), 'Today', fill=(255, 255, 255), font=font)
    d.text((a.width + 20, 5), 'Native', fill=(255, 255, 255), font=font)
    im.paste(a, (0, 28))
    im.paste(b, (a.width + 12, 28))
    im.save(out)


def electron_rect(png, work_unused=None):
    return doc_rect(png)


def show(title, rows_e, rows_n):
    print(f'--- {title}   (today | native)')
    for a, b in zip(rows_e, rows_n):
        print(f'  {a}   {b}')


def main():
    os.makedirs(OUT, exist_ok=True)
    notes = []
    with tempfile.TemporaryDirectory() as work:
        for sc in ONLY:
            colours, how, *more = sc.split('-')
            two, esc, box = colours == '2', how == 'esc', 'box' in more
            doc = fixture(work, two)
            e = run_electron(work, sc, two, esc, doc, box)
            n = run_native(work, sc, two, esc, doc, box)
            print(f'=== {sc}: today {e["state"]}, native selection after Escape: see {n["aftersel.png"]}')
            show('single stamp', e['single'], n['single'])
            show('drag', e['drag'], n['drag'])
            for k in ('made', 'aftersel'):
                src = os.path.join(work, f'n-{sc}-{k}.png')
                if os.path.exists(src):
                    shutil.copy(src, os.path.join(OUT, f'native-{sc}-{k}.png'))
            notes.append({'scenario': sc, 'today': {'state': e['state'], 'single': e['single'], 'drag': e['drag']}, 'native': {'single': n['single'], 'drag': n['drag']}})
            raw = os.path.join(OUT, 'raw')
            os.makedirs(raw, exist_ok=True)
            for kind in ('single', 'drag'):
                shutil.copy(e[kind + '.png'], os.path.join(raw, f'today-{sc}-{kind}.png'))
                shutil.copy(n[kind + '.png'], os.path.join(raw, f'native-{sc}-{kind}.png'))
            for kind in ('single', 'drag'):
                er = e['rect']
                side_by_side(e[kind + '.png'], n[kind + '.png'], n['rect'], os.path.join(OUT, f'{sc}-{kind}.png'), (er[0] - 12, er[1] - 12, er[2] + 12, er[3] + 12))
    json.dump(notes, open(os.path.join(OUT, 'grids.json'), 'w'), indent=1)


if __name__ == '__main__':
    main()
