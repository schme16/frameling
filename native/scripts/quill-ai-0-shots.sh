#!/bin/bash
# Quill's live pencils, framed drawings on his wall and the sprite on his floor, in the native app on a hidden X display of its own (never
# the desktop someone is using). A real run: strokes drawn with the mouse in two colours from the Colours panel (his pencils take them), the
# drawing saved (it hangs on his wall), then a pixel sprite saved (it lies on his floor). One theme a run. Needs `cargo build -p fl-app` in
# native/ (or BIN=), xdotool, ffmpeg, ImageMagick and Python.
#
#   native/scripts/quill-ai-0-shots.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/quill-ai-0}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-${CARGO_TARGET_DIR:-$root/native/target}/debug/frameling}
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; [ -n "${KEEP:-}" ] && echo "kept $work" || rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-410}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 410); Xvfb ":$D" -screen 0 1600x1200x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.6
export DISPLAY=:$D
python3 "$root/native/help-media/make-docs.py" "$work/docs" >/dev/null
# The two blank drawings ship with the same id, and a drawing saved again replaces the one with its id: give the pixel one its own.
python3 - "$work/docs/blank-pixel.frameling" <<'PY'
import sys, zipfile, json, shutil
p = sys.argv[1]
with zipfile.ZipFile(p) as z:
    items = {n: z.read(n) for n in z.namelist()}
d = json.loads(items["doc.json"]); d["id"] = "d-sprite-evidence"; items["doc.json"] = json.dumps(d).encode()
with zipfile.ZipFile(p, "w", zipfile.ZIP_DEFLATED) as z:
    for n, b in items.items(): z.writestr(n, b)
PY
export FRAMELING_CONFIG_DIR=$work/cfg FRAMELING_AUDIO=null FRAMELING_PET_LOOK_MS=3600000 FRAMELING_AUTOMATION_DIR=$work/saved
mkdir -p "$FRAMELING_CONFIG_DIR" "$work/saved"
printf '{"theme":"%s","showWelcome":false,"firstDrawn":true}' "$theme" > "$FRAMELING_CONFIG_DIR/shell.json"
printf '{"workspace.follow":"never"}\n' > "$FRAMELING_CONFIG_DIR/choices.json"
printf '{"x":1030,"y":10,"w":420,"h":760}' > "$FRAMELING_CONFIG_DIR/quill-house.json"
# Closeness enough for two tricks, and not a colour tasted yet: his pencils are the art's own.
printf '{"metAt":1,"closeness":40,"days":9,"lastDay":"%s","colours":[],"things":[],"seen":["trick:double-hop","trick:bow"],"presents":[],"lastPresentAt":0}' "$(date +%F)" > "$FRAMELING_CONFIG_DIR/quill-pet.json"

start() { # doc, workspace, extra
  "$BIN" "$1" --theme "$theme" --size 1000x1000 --workspace "$2" --run view.panel.colors --run quillPet.open >"$work/app.log" 2>&1 & app=$!; pids+=($app)
  for _ in $(seq 1 160); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
  [ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
  xdotool windowmove "$WIN" 0 0; sleep 6
  xdotool windowfocus --sync "$WIN" 2>/dev/null || true
}
stop() {
  kill "$app" 2>/dev/null; wait "$app" 2>/dev/null; sleep 1
  # Closed the hard way on purpose, so the next start shouldn't greet it with the crash note: keep only what he remembers.
  find "$FRAMELING_CONFIG_DIR" -mindepth 1 ! -name 'shell.json' ! -name 'choices.json' ! -name 'quill-*.json' -delete
}
shot() { import -window root "$work/full.png"; convert "$work/full.png" -crop "$2" +repage ${3:+-filter point -resize $3 +repage} "$out/$1-$theme.png"; }
click() { xdotool mousemove "$1" "$2"; sleep 0.25; xdotool click 1; sleep 0.5; }
stroke() { # points...
  xdotool mousemove "$1" "$2"; sleep 0.15; xdotool mousedown 1; sleep 0.1; shift 2
  while [ $# -gt 1 ]; do xdotool mousemove "$1" "$2"; sleep 0.04; shift 2; done
  xdotool mouseup 1; sleep 0.8
}
# Colours panel (window coordinates): a red from the palette, then blue and green from the "This drawing" row, which keeps its place.
RED=663,757; BLUE=825,525; GREEN=889,525
swatch() { click "${1%,*}" "${1#*,}"; }

# ---- 1. the vector drawing: three colours, then saved
start "$work/docs/blank-vector.frameling" draw
ffmpeg -y -loglevel error -f x11grab -framerate 24 -video_size 1450x780 -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
sleep 2
shot pencils-before "420x440+1030+10" 150%
swatch $RED;    # A zig-zag fills a patch, so the little picture on his wall has something in it.
         stroke 220 330 380 330 380 333 220 333 220 336 380 336 380 339 220 339 220 342 380 342 380 345 220 345 220 348 380 348 380 351 220 351 220 354 380 354 380 357 220 357 220 360 380 360 380 363 220 363
sleep 2.5       # the hint takes a moment to come up
click 695 923   # "Not now" on the first-mark hint, which has him called away while it is up
sleep 10        # and he walks back in
swatch $BLUE;   stroke 220 410 380 410 380 413 220 413 220 416 380 416 380 419 220 419 220 422 380 422 380 425 220 425 220 428 380 428 380 431 220 431 220 434 380 434 380 437 220 437 220 440 380 440 380 443 220 443
sleep 6
swatch $GREEN;  stroke 400 340 520 340 520 343 400 343 400 346 520 346 520 349 400 349 400 352 520 352 520 355 400 355 400 358 520 358 520 361 400 361 400 364 520 364 520 367 400 367 400 370 520 370 520 373 400 373 400 376 520 376 520 379 400 379 400 382 520 382 520 385 400 385 400 388 520 388 520 391 400 391 400 394 520 394 520 397 400 397 400 400 520 400 520 403 400 403 400 406 520 406 520 409 400 409 400 412 520 412 520 415 400 415
sleep 7
shot pencils-recoloured "420x440+1030+10" 150%
cp "$work/full.png" "$work/debug-vector.png"
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
ffmpeg -y -loglevel error -i "$work/raw.mp4" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "crop=420:440:1030:10,scale=630:660:flags=neighbor" -movflags +faststart -an "$out/pencils-change-$theme.mp4"
xdotool key ctrl+s; sleep 2
click 666 680   # OK on the "Undo steps in the file" question (it is remembered)
sleep 5
shot wall-drawing "420x260+1030+10" 200%
stop

# ---- 2. a pixel sprite on the floor (his wall keeps the drawing)
start "$work/docs/blank-pixel.frameling" pixel
click 48 297    # the pencil
click 229 617   # yellow, from "Swatches"
for y in 330 337 344 351 358 365 372 379 386 393; do stroke 480 $y 586 $y; done
click 165 617   # dark
click 506 345; click 506 352; click 552 345; click 552 352
for x in 515 522 529 536 543; do click $x 372; done
sleep 1
click 695 923   # "Not now", if the first-mark hint is up
xdotool key ctrl+s; sleep 2
click 666 680   # OK on the "Undo steps in the file" question, if it is asked again
sleep 4
click 905 67    # close the Preview panel, which would otherwise have him out keeping an eye on it
sleep 9
shot sprite-floor "420x260+1030+10" 200%
stop
echo "done: $out"
