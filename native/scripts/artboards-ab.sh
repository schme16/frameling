#!/bin/bash
# Artboards and the clip flow in the Electron app and in the native one, side by side: a short H.264 clip (Electron on the left) of making
# boards with the Artboard tool and moving one, making a variation, the Artboards panel, and the Clip flow panel playing, and a picture
# of how each scene ends, in one theme. Each app runs on a hidden X display of its own (never the desktop someone is using) and is
# driven by the X test extension (xdotool), the real way a pointer and keys reach a window. The same little film is opened in both and the
# same moves are made in document pixels, each app's board found on its screen from a picture. Needs `npm run build` in the repo,
# `cargo build -p fl-app` in native/ (or BIN=), xdotool, ffmpeg, ImageMagick and Python with PIL.
#
#   native/scripts/artboards-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-artboards}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-190}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 190); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5

python3 "$root/native/scripts/artboards-doc.py" "$work/hero.frameling"

# Electron: display A.
cat > "$work/steps.json" <<JSON
[
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
 {"eval": "__framelingIo.openPath('$work/hero.frameling')"},
 {"wait": 1500},
 {"wait": 150000}
]
JSON
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 170 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >"$work/electron.log" 2>&1) & pids+=($!)
# Native: display B.
mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" timeout 170 "$BIN" "$work/hero.frameling" --size ${W}x${H} --theme "$theme" >"$work/native.log" 2>&1) & pids+=($!)
sleep 10
WINB=$(DISPLAY=:$DB xdotool search --name 'Frameling$' 2>/dev/null | head -1)
[ -n "$WINB" ] && DISPLAY=:$DB xdotool windowmove "$WINB" 0 0
focus_b() { [ -n "$WINB" ] && DISPLAY=:$DB xdotool windowfocus --sync "$WINB" 2>/dev/null; true; }
focus_b
# Both show every board first (Fit all artboards).
DISPLAY=:$DA xdotool key ctrl+alt+0; DISPLAY=:$DB xdotool key ctrl+alt+0; sleep 1.5
DISPLAY=:$DA import -window root "$work/a-before.png"
DISPLAY=:$DB import -window root "$work/b-before.png"

# Where the first board is on each screen (its cream colour, the biggest run on a row), so the moves land on the same boards.
python3 - "$work" <<'PY'
import json, sys
from PIL import Image
work = sys.argv[1]
def board(path):
    im = Image.open(path).convert("RGB"); w, h = im.size; px = im.load()
    want = [(255, 247, 230)]
    best = None
    for y in range(80, h - 150):
        run = 0; start = 0
        for x in range(0, w - 420):
            if px[x, y] in want:
                if run == 0: start = x
                run += 1
            else:
                if run > 120 and (best is None or run > best[2]): best = (start, y, run)
                run = 0
        if run > 120 and (best is None or run > best[2]): best = (start, y, run)
    x0, y, run = best
    col = x0 + 4
    ys = [yy for yy in range(h) if px[col, yy] in want]
    return [x0, min(ys), x0 + run - 1, max(ys)]
json.dump({"a": board(work + "/a-before.png"), "b": board(work + "/b-before.png")}, open(work + "/pages.json", "w"))
print(open(work + "/pages.json").read())
PY

python3 - "$work" <<'PY'
import json, shlex, sys
work = sys.argv[1]
pages = json.load(open(work + "/pages.json"))
D = 0.35
def build(key):
    x0, y0, x1, y1 = pages[key]
    s = (y1 - y0 + 1) / 270.0
    P = lambda x, y: (int(round(x0 + x * s)), int(round(y0 + y * s)))
    def drag(a, b, steps=14):
        (ax, ay), (bx, by) = P(*a), P(*b)
        c = ["mousemove", str(ax), str(ay), "sleep", "0.2", "mousedown", "1", "sleep", "0.08"]
        px, py = ax, ay
        for i in range(1, steps + 1):
            x = int(round(ax + (bx - ax) * i / steps)); y = int(round(ay + (by - ay) * i / steps))
            c += ["mousemove_relative", "--", str(x - px), str(y - py), "sleep", "0.03"]; px, py = x, y
        return c + ["sleep", "0.08", "mouseup", "1", "sleep", str(D)]
    def keys(k): return ["key", k, "sleep", "0.5"]
    def palette(text): return ["key", "ctrl+k", "sleep", "0.8", "\n", "type", "--delay", "70", text, "\n", "sleep", "1.0", "key", "Return", "sleep", "1.2"]
    scenes = {}
    scenes["boards"] = keys("shift+w") + drag((0, 330), (300, 480)) + drag((450, 40), (450, 360), 18) + ["sleep", "0.8"]
    scenes["variation"] = keys("Escape") + palette("make a variation (linked copy)") + ["sleep", "0.8"]
    scenes["flow"] = palette("go to the original of this variation") + palette("previous artboard") + palette("clip flow (state machine)") + palette("try the clip flow") + ["sleep", "3.0"]
    scenes["panel"] = palette("find an artboard by name") + ["sleep", "1.0"]
    return scenes
for key in ("a", "b"):
    for name, cmd in build(key).items():
        lines, cur = [], []
        for c in cmd + ["\n"]:
            if c == "\n":
                if cur: lines.append(cur)
                cur = []
            else:
                cur.append(c)
        open(f"{work}/{name}-{key}", "w").write("".join("xdotool " + " ".join(shlex.quote(x) for x in l) + "\n" for l in lines))
PY

rec() { ffmpeg -y -loglevel error -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$1+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }
for scene in boards variation flow panel; do
  RA=$(rec $DA "$work/$scene-a.mp4"); RB=$(rec $DB "$work/$scene-b.mp4")
  sleep 1.0
  focus_b
  DISPLAY=:$DA bash "$work/$scene-a" & XA=$!
  DISPLAY=:$DB bash "$work/$scene-b" & XB=$!
  wait $XA $XB
  sleep 0.8
  DISPLAY=:$DA import -window root "$work/$scene-a-after.png"
  DISPLAY=:$DB import -window root "$work/$scene-b-after.png"
  kill -TERM $RA $RB 2>/dev/null; while kill -0 $RA 2>/dev/null || kill -0 $RB 2>/dev/null; do sleep 0.2; done
  ffmpeg -y -loglevel error -i "$work/$scene-a.mp4" -i "$work/$scene-b.mp4" -filter_complex "[0:v][1:v]hstack=inputs=2,scale=2000:-2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/artboards-$scene-$theme-side-by-side.mp4"
  convert "$work/$scene-a-after.png" "$work/$scene-b-after.png" +append -resize 2000x "$out/artboards-$scene-$theme-side-by-side.png"
done
ls -l "$out"/artboards-*-$theme-*
