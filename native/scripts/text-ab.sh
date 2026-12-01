#!/bin/bash
# Typing and editing text in the Electron app and in the native one, side by side: a short H.264 clip (Electron left, native right) of
# the Text tool: click and type, a new line, moving the caret, selecting, typing over a selection, Undo, and a second text, in one theme. Each app runs on a hidden X display of its own, and is driven by xdotool, the
# real way a key and a pointer reach a window. Needs `npm run build` in the repo, `cargo build --release -p fl-app` in native/ (or BIN=),
# xdotool, ffmpeg, ImageMagick and Python with PIL.
#
#   native/scripts/text-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-text}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/release/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-190}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 190); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5

mkdir -p "$work/blank"
cat > "$work/blank/doc.json" <<JSON
{"format":"frameling","version":5,"lineage":true,"id":"d_blank","name":"Untitled","width":1280,"height":720,"fps":12,"length":24,"background":"#ffffff","layers":[{"id":"l1","name":"Layer 1","kind":"vector","visible":true,"locked":false,"opacity":1,"cels":[]}],"drawings":{},"clips":[],"markers":[],"swatches":[]}
JSON
printf '{"format":"frameling","version":5,"app":"text-ab","created":"2026-12-01T00:00:00.000Z","name":"Blank"}' > "$work/blank/manifest.json"
(cd "$work/blank" && zip -q ../blank.frameling manifest.json doc.json)

cat > "$work/steps.json" <<JSON
[
 {"eval": "__frameling.dock.applyWorkspace('draw'); __frameling.blank(true); true"},
 {"wait": 1200},
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
 {"wait": 90000}
]
JSON
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 100 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >/dev/null 2>&1) & pids+=($!)
mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" timeout 100 "$BIN" "$work/blank.frameling" --size ${W}x${H} --theme "$theme" >/dev/null 2>&1) & pids+=($!)
sleep 9
# No window manager on these displays, so give each window the keyboard, as a window manager would. Without it the keys go nowhere.
for d in $DA $DB; do
    w=$(DISPLAY=:$d xdotool search --onlyvisible --name 'Frameling' 2>/dev/null | head -1)
    [ -n "$w" ] && { DISPLAY=:$d xdotool windowmove "$w" 0 0 2>/dev/null; DISPLAY=:$d xdotool windowfocus --sync "$w" 2>/dev/null; }
done
sleep 1
DISPLAY=:$DA import -window root "$work/a-before.png"
DISPLAY=:$DB import -window root "$work/b-before.png"

# Where each app's page is on its screen (the white rectangle), found from a picture of each.
python3 - "$work" <<'PY'
import json, sys
from PIL import Image
work = sys.argv[1]
def page(path):
    im = Image.open(path).convert("RGB"); w, h = im.size; px = im.load()
    y = h // 2
    xs = [x for x in range(w) if px[x, y] == (255, 255, 255)]
    x = xs[len(xs) // 2]
    ys = [yy for yy in range(h) if px[x, yy] == (255, 255, 255)]
    xs = [xx for xx in range(w) if px[xx, ys[len(ys) // 2]] == (255, 255, 255)]
    return [min(xs), min(ys), max(xs), max(ys)]
json.dump({"a": page(work + "/a-before.png"), "b": page(work + "/b-before.png")}, open(work + "/pages.json", "w"))
PY
python3 - "$work" <<'PY'
import json, sys
work = sys.argv[1]
pages = json.load(open(work + "/pages.json"))
for key in ("a", "b"):
    x0, y0, x1, y1 = pages[key]
    s = (x1 - x0 + 1) / 1280.0
    at = lambda x, y: [str(int(round(x0 + x * s))), str(int(round(y0 + y * s)))]
    k = lambda *names: [w for n in names for w in ("key", "--clearmodifiers", n, "sleep", "0.14")]
    out = ["mousemove", *at(80, 60), "sleep", "0.3", "key", "--clearmodifiers", "t", "sleep", "0.6"]
    out += ["mousemove", *at(130, 140), "sleep", "0.3", "click", "1", "sleep", "0.8", "type", "--delay", "70", "Hello, Frameling!", "sleep", "0.6"]
    out += k("Return") + ["type", "--delay", "70", "Typing, then editing", "sleep", "0.8"]
    out += k("Left", "Left", "Left", "Left", "Left", "Left", "Left", "Left") + ["sleep", "0.4"]
    out += k("shift+Left", "shift+Left", "shift+Left", "shift+Left", "shift+Left", "shift+Left", "shift+Left") + ["sleep", "0.9"]
    out += ["type", "--delay", "70", "WRITING", "sleep", "0.9"]
    out += k("ctrl+z") + ["sleep", "0.9"]
    out += k("ctrl+shift+z") + ["sleep", "0.7"]
    out += k("Escape") + ["sleep", "0.5"]
    out += ["mousemove", *at(130, 400), "sleep", "0.3", "click", "1", "sleep", "0.8", "type", "--delay", "70", "A second text", "sleep", "0.6"]
    out += k("ctrl+a") + ["sleep", "0.9"] + k("Escape") + ["sleep", "0.4", "mousemove", "20", "880", "sleep", "1.0"]
    # One xdotool call per command, so the typed words stay one argument.
    import shlex
    lines, cur = [], []
    for w in out:
        if w in ("mousemove", "key", "type", "click", "sleep") and cur:
            lines.append(cur); cur = []
        cur.append(w)
    lines.append(cur)
    open(f"{work}/moves-{key}", "w").write("\n".join(("sleep " + l[1]) if l[0] == "sleep" else "xdotool " + " ".join(shlex.quote(x) for x in l) for l in lines) + "\n")
PY

rec() { ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }
RA=$(rec $DA "$work/a.mp4"); RB=$(rec $DB "$work/b.mp4")
sleep 1.2
DISPLAY=:$DA bash "$work/moves-a" & XA=$!
DISPLAY=:$DB bash "$work/moves-b" & XB=$!
wait $XA $XB
DISPLAY=:$DA import -window root "$work/a-after.png"
DISPLAY=:$DB import -window root "$work/b-after.png"
sleep 0.5
kill -TERM $RA $RB 2>/dev/null; while kill -0 $RA 2>/dev/null || kill -0 $RB 2>/dev/null; do sleep 0.2; done
cp "$work/a-after.png" "$out/typing-$theme-electron.png"; cp "$work/b-after.png" "$out/typing-$theme-native.png"
convert "$out/typing-$theme-electron.png" "$out/typing-$theme-native.png" +append "$out/typing-$theme-side-by-side.png"
# Both clips side by side, Electron on the left, even sizes, H.264.
ffmpeg -y -loglevel error -i "$work/a.mp4" -i "$work/b.mp4" -filter_complex "[0:v][1:v]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/typing-$theme-side-by-side.mp4"
ls -l "$out"/typing-$theme-*
