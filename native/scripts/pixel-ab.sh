#!/bin/bash
# The same pixel gestures made in the Electron app and in the native one, side by side: a short H.264 clip and a picture of the end, in one
# theme (Electron on the left). Each app runs on a hidden X display of its own (never the desktop someone is using) and is driven by the X
# test extension (xdotool), the real way a pointer and keys reach a window. The gestures are in art pixels, so both land on the same pixels;
# each app's page is found on its screen from a picture. Needs the renderer in dist/renderer (`npm run build`, or a `vite build --outDir`
# linked there), `cargo build --release -p fl-app` in native/, xdotool, ffmpeg, ImageMagick and Python with PIL.
#
#   native/scripts/pixel-ab.sh <pencil|fill|selection|palette|gradient|zoom|copypaste|magnetic|brushsel|saved> <dark|light> <outDir>
# AB_COLOURS="#d64034,#2a3a8a" sets Paint and Back in both apps first (the gradient scene needs both).
set -u
scene=${1:-pencil}; theme=${2:-dark}; out=${3:-brand/ab/native-pixel-1}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/release/frameling}
W=1400; H=900
COLOURS=${AB_COLOURS:-}
SET_COLOURS=''
if [ -n "$COLOURS" ]; then SET_COLOURS=", color: '${COLOURS%%,*}', fillColor: '${COLOURS##*,}'"; fi
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-210}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 210); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5

# A blank pixel drawing for the native app, the same as Electron's Blank pixel: 32 by 32 pixels, each 8 wide, 4 frames at 12 a second.
mkdir -p "$work/blank"
cat > "$work/blank/doc.json" <<JSON
{"format":"frameling","version":5,"lineage":true,"id":"d_blank","name":"Untitled","width":256,"height":256,"fps":12,"length":4,"background":"#ffffff","layers":[{"id":"l1","name":"Pixels","kind":"pixel","pixelSize":8,"visible":true,"locked":false,"opacity":1,"cels":[]}],"drawings":{},"clips":[],"markers":[],"swatches":[]}
JSON
printf '{"format":"frameling","version":5,"app":"pixel-ab","created":"2026-12-01T00:00:00.000Z","name":"Blank"}' > "$work/blank/manifest.json"
(cd "$work/blank" && zip -q ../blank.frameling manifest.json doc.json)

cat > "$work/steps.json" <<JSON
[
 {"eval": "__frameling.dock.applyWorkspace('pixel'); true"},
 {"wait": 700},
 {"eval": "__frameling.template('blank-pixel'); true"},
 {"wait": 500},
 {"eval": "(() => { const st = __frameling.store(); const d = structuredClone(st.get().doc); d.background = '#ffffff'; st.load(d); })(); true"},
 {"wait": 300},
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); __frameling.store().setUi({ tool: 'pencil'$SET_COLOURS }); __frameling.run('view.fit'); __frameling.run('view.pixelGrid'); true"},
 {"wait": 90000}
]
JSON
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 110 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >/dev/null 2>&1) & pids+=($!)
mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" timeout 110 "$BIN" "$work/blank.frameling" --size ${W}x${H} --theme "$theme" --workspace pixel --run view.pixelGrid ${COLOURS:+--colours "$COLOURS"} >/dev/null 2>&1) & pids+=($!)
sleep 10
# With no window manager nothing has the keyboard until it is given it.
WINB=$(DISPLAY=:$DB xdotool search --name 'Frameling$' | head -1); [ -n "$WINB" ] && DISPLAY=:$DB xdotool windowfocus $WINB
DISPLAY=:$DA import -window root "$work/a-before.png"
DISPLAY=:$DB import -window root "$work/b-before.png"
[ -n "${AB_DEBUG:-}" ] && cp "$work/a-before.png" "$out/debug-a-before.png" && cp "$work/b-before.png" "$out/debug-b-before.png"

python3 - "$work" "$scene" <<'PY'
import json, sys
from PIL import Image
work, scene = sys.argv[1:3]
def page(path):
    im = Image.open(path).convert("RGB"); w, h = im.size; px = im.load()
    white = lambda x, y: min(px[x, y]) >= 250
    # Runs of pure white along the middle row; the page is the longest (the Preview panel has a white box too).
    def runs(n, at):
        out, start = [], None
        for i in range(n + 1):
            on = i < n and at(i)
            if on and start is None: start = i
            if not on and start is not None: out.append((start, i - 1)); start = None
        # A pointer's outline can cut the page's white in two: runs a few pixels apart are one.
        merged = []
        for r in out:
            if merged and r[0] - merged[-1][1] <= 40: merged[-1] = (merged[-1][0], r[1])
            else: merged.append(r)
        return merged
    # A grid line can lie along any one row, so a few rows near the middle are tried and the longest run wins.
    x0, x1 = max((r for k in range(0, 40, 3) for r in runs(w, lambda x, k=k: white(x, h // 2 + k))), key=lambda r: r[1] - r[0])
    cx = (x0 + x1) // 2
    y0, y1 = max((r for k in range(0, 40, 3) for r in runs(h, lambda y, k=k: white(cx + k, y))), key=lambda r: r[1] - r[0])
    return [x0, y0, x1, y1]
pages = {"a": page(work + "/a-before.png"), "b": page(work + "/b-before.png")}
print("pages", pages, file=sys.stderr)
# The gestures, in art pixels (the page is 32 by 32 of them): keys, drags (slow, through every point) and clicks.
G = {
 "pencil": [("key", "p"),
   ("drag", [(3, 27), (7, 23), (11, 25), (15, 19), (19, 21), (25, 13), (28, 6)]),
   ("drag", [(4, 4), (5, 4), (5, 5), (6, 5), (6, 6), (7, 6), (7, 7), (8, 7), (8, 8), (9, 8), (9, 9), (10, 9)]),
   ("drag", [(18, 5), (22, 5), (23, 9), (19, 10), (18, 5)])],
 "t": [("key","p"),("drag",[(4,5),(20,5)]),("drag",[(4,10),(20,10)]),("drag",[(4,15),(20,15)]),("drag",[(4,20),(20,20)])],
 "fill": [("key", "r"), ("drag", [(5, 5), (24, 21)]), ("key", "r"), ("drag", [(10, 9), (17, 15)]),
   ("key", "g")] + [("key", "bracketright")] * 5 + [("click", (7, 7))] + [("key", "bracketright")] * 4 + [("click", (13, 12))] + [("key", "bracketright")] * 3 + [("click", (20, 18))],
 "selection": [("key", "r"), ("drag", [(6, 6), (15, 14)]), ("key", "p"), ("drag", [(9, 8), (12, 10), (10, 12)]),
   ("key", "v"), ("drag", [(4, 4), (17, 16)]), ("drag", [(10, 10), (14, 12), (19, 14), (24, 14)]), ("click", (29, 29))],
 "gradient": [("key", "f"), ("drag", [(3, 4), (28, 6)]), ("wait", 1.2), ("key", "v"), ("drag", [(8, 8), (24, 24)]), ("key", "f"), ("drag", [(8, 24), (24, 8)]), ("wait", 1.2)],
 "zoom": [("key", "p"), ("drag", [(10, 12), (14, 10), (18, 12), (22, 10)]), ("drag", [(12, 17), (16, 21), (20, 17)]), ("wait", 0.8), ("key", "3"), ("wait", 1.4), ("key", "4"), ("wait", 1.4), ("key", "2"), ("wait", 1.4), ("key", "1"), ("wait", 1.2)],
 "copypaste": [("key", "r"), ("drag", [(5, 5), (14, 12)]), ("key", "p"), ("drag", [(7, 7), (12, 10)]), ("key", "v"), ("drag", [(4, 4), (16, 14)]), ("wait", 0.6), ("key", "ctrl+c"), ("wait", 0.6), ("key", "ctrl+v"), ("wait", 0.8), ("drag", [(10, 9), (20, 17)]), ("wait", 0.6), ("key", "ctrl+v"), ("wait", 0.8), ("drag", [(10, 9), (18, 22)]), ("wait", 0.6), ("click", (29, 3))],
 "magnetic": [("key", "r"), ("drag", [(7, 7), (17, 15)]), ("key", "p"), ("drag", [(21, 20), (24, 20), (24, 24), (28, 24)]), ("wait", 0.4),
   ("key", "shift+e"), ("click", (6, 6)), ("click", (18, 6)), ("click", (18, 16)), ("move", (8, 14)), ("wait", 0.8), ("key", "Return"), ("wait", 1.0), ("key", "v"), ("drag", [(12, 11), (16, 18)]), ("wait", 0.8)],
 "brushsel": [("key", "p"), ("drag", [(5, 5), (9, 5), (9, 9)]), ("drag", [(5, 7), (7, 7)]), ("key", "v"), ("drag", [(4, 4), (11, 11)]), ("wait", 0.5),
   ("key", "ctrl+alt+b"), ("wait", 1.0), ("click", (14, 20)), ("click", (22, 20)), ("drag", [(10, 26), (28, 26)]), ("wait", 0.8)],
 "saved": [("key", "r"), ("drag", [(5, 5), (15, 12)]), ("key", "v"), ("drag", [(4, 4), (16, 13)]), ("wait", 0.5),
   ("key", "ctrl+k"), ("wait", 0.6), ("type", "Save the selection"), ("wait", 0.6), ("key", "Return"), ("wait", 1.0), ("type", "Roof"), ("wait", 0.4), ("key", "Return"), ("wait", 0.8),
   ("key", "Escape"), ("click", (28, 28)), ("wait", 0.5), ("key", "ctrl+k"), ("wait", 0.6), ("type", "Saved selections"), ("wait", 0.6), ("key", "Return"), ("wait", 1.4)],
 "palette": [("key", "p"), ("drag", [(4, 6), (10, 6), (16, 10)]), ("key", "bracketright"), ("drag", [(4, 12), (10, 12), (16, 16)]),
   ("key", "bracketright"), ("drag", [(4, 18), (10, 18), (16, 22)]), ("key", "bracketright"), ("drag", [(4, 24), (10, 24), (16, 28)]),
   ("key", "bracketleft"), ("click", (24, 6)), ("key", "bracketleft"), ("click", (24, 10))],
}[scene]
for key in ("a", "b"):
    x0, y0, x1, y1 = pages[key]
    s = (x1 - x0 + 1) / 32.0
    at = lambda c: (int(round(x0 + (c[0] + 0.5) * s)), int(round(y0 + (c[1] + 0.5) * s)))
    out = ["mousemove", str(at((16, 16))[0]), str(at((16, 16))[1]), "sleep", "0.6"]
    for kind, v in G:
        if kind == "key":
            out += ["key", v, "sleep", "0.35"]
        elif kind == "wait":
            out += ["sleep", str(v)]
        elif kind == "type":
            # xdotool's own type would swallow the commands after it, so every character goes as a key.
            for ch in v:
                out += ["key", "space" if ch == " " else ch, "sleep", "0.06"]
            out += ["sleep", "0.3"]
        elif kind == "move":
            x, y = at(v)
            out += ["mousemove", str(x), str(y), "sleep", "0.3"]
        elif kind == "click":
            x, y = at(v)
            out += ["mousemove", str(x), str(y), "sleep", "0.15", "mousedown", "1", "sleep", "0.08", "mouseup", "1", "sleep", "1.0"]
        else:
            pts = [at(c) for c in v]
            out += ["mousemove", str(pts[0][0]), str(pts[0][1]), "sleep", "0.15", "mousedown", "1", "sleep", "0.2"]
            px, py = pts[0]
            for x, y in pts[1:]:
                n = max(abs(x - px), abs(y - py)) // 6 + 1
                for i in range(1, n + 1):
                    nx, ny = px + (x - px) * i // n, py + (y - py) * i // n
                    out += ["mousemove", str(nx), str(ny), "sleep", "0.035"]
                px, py = x, y
            out += ["sleep", "0.08", "mouseup", "1", "sleep", "1.0"]
    open(f"{work}/moves-{key}", "w").write(" ".join(out))
PY

rec() { ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }
RA=$(rec $DA "$work/a.mp4"); RB=$(rec $DB "$work/b.mp4")
sleep 1.2
DISPLAY=:$DA xdotool $(cat "$work/moves-a") 2>"$work/xa.err" & XA=$!
DISPLAY=:$DB xdotool $(cat "$work/moves-b") 2>"$work/xb.err" & XB=$!
wait $XA $XB
head -c 300 "$work/xa.err" "$work/xb.err" >&2
sleep 1.2
DISPLAY=:$DA import -window root "$out/$scene-$theme-electron.png"
DISPLAY=:$DB import -window root "$out/$scene-$theme-native.png"
kill -TERM $RA $RB 2>/dev/null; while kill -0 $RA 2>/dev/null || kill -0 $RB 2>/dev/null; do sleep 0.2; done
convert "$out/$scene-$theme-electron.png" "$out/$scene-$theme-native.png" +append "$out/$scene-$theme-side-by-side.png"
ffmpeg -y -loglevel error -i "$work/a.mp4" -i "$work/b.mp4" -filter_complex "[0:v][1:v]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/$scene-$theme-side-by-side.mp4"
ls -l "$out"/$scene-$theme-*
