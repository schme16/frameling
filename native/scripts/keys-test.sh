#!/bin/bash
# Types keys at the native app with xdotool, on a hidden X display, and checks the commands they ran. This is the way a person's keys
# reach the window (the X test extension), so it finds what a plain command call can't: whether egui gets the key at all.
#
#   native/scripts/keys-test.sh            (needs xdotool, ImageMagick, Python with PIL, a built native/target/debug/frameling)
#
# The app prints a line for every command it runs when FRAMELING_LOG_COMMANDS is set; the keys are checked against those lines.
#
# One thing to know about a bare Xvfb: with no window manager nothing ever gives the window the X input focus (it stays on
# PointerRoot), so the window is never told it has the keyboard and drops every key. A window manager does that for a person. Here the
# script does it with `xdotool windowfocus`. Without it Ctrl+Z, Delete and every other key arrive as nothing at all.
set -u
if [ -z "${FRAMELING_IN_XVFB:-}" ]; then
    export FRAMELING_IN_XVFB=1
    exec xvfb-run -a -s "-screen 0 1400x900x24" "$0" "$@"
fi
cd "$(dirname "$0")/.."
BIN=${BIN:-./target/debug/frameling}
work=$(mktemp -d)
cfg=$(mktemp -d)
APP=""
cleanup() { [ -n "$APP" ] && kill "$APP" 2>/dev/null; [ -n "${KEEP:-}" ] && cp "$work"/*.png "$KEEP"/ 2>/dev/null; rm -rf "$work" "$cfg"; }
trap cleanup EXIT

# A blank page: a zip of a manifest and a document with one empty vector layer.
mkdir -p "$work/blank"
cat > "$work/blank/doc.json" <<JSON
{"format":"frameling","version":5,"lineage":true,"id":"d_blank","name":"Untitled","width":1280,"height":720,"fps":12,"length":24,"background":"#ffffff","layers":[{"id":"l1","name":"Layer 1","kind":"vector","visible":true,"locked":false,"opacity":1,"cels":[]}],"drawings":{},"clips":[],"markers":[],"swatches":[]}
JSON
printf '{"format":"frameling","version":5,"app":"keys-test","created":"2026-12-01T00:00:00.000Z","name":"Blank"}' > "$work/blank/manifest.json"
(cd "$work/blank" && zip -q ../blank.frameling manifest.json doc.json)

printf '{"showWelcome":false}' > "$cfg/shell.json"
FRAMELING_CONFIG_DIR="$cfg" FRAMELING_LOG_COMMANDS=1 WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$work/blank.frameling" --size 1400x900 > "$work/app.log" 2>&1 &
APP=$!
WIN=""
for _ in $(seq 1 80); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "$WIN" ] && break; sleep 0.25; done
[ -n "$WIN" ] || { echo "the window never appeared"; cat "$work/app.log"; exit 1; }
xdotool windowmove "$WIN" 0 0
sleep 5

fail=0
ran() { grep -c "^COMMAND $1\$" "$work/app.log"; }
# The pointer goes off the page first: over it, the brush draws its ring.
shot() { xdotool mousemove 20 20; sleep 0.5; import -window root "$work/$1.png"; }
# Only the page is compared: the colours used lately (beside it) change when you draw, and Undo doesn't take those back.
PAGE=""
same() { [ "$(compare -metric AE ${PAGE:+-crop $PAGE +repage} "$work/$1.png" "$work/$2.png" null: 2>&1 | cut -d' ' -f1)" = 0 ]; }
check() { # name, command, wanted count
    local n; n=$(ran "$2")
    if [ "$n" = "$3" ]; then echo "ok    $1 ($2 x$n)"; else echo "FAIL  $1: $2 ran $n times, wanted $3"; fail=1; fi
}
key() { xdotool key --clearmodifiers "$@"; sleep 0.5; }

# Without the focus, the keys go nowhere. This is the thing the script has to do for the window, and the proof that it is the cause.
xdotool mousemove 20 20; sleep 0.3
xdotool key ctrl+k; sleep 0.8
check "Ctrl+K before the window has the focus" view.commandPalette 0
xdotool windowfocus --sync "$WIN"; sleep 0.5
key ctrl+k; check "Ctrl+K once it has" view.commandPalette 1
key Escape

# The page: the white rectangle across the middle of the picture.
shot blank
read -r X0 Y0 X1 Y1 <<<"$(python3 - "$work/blank.png" <<'PY'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB"); w, h = im.size; px = im.load()
y = h // 2
xs = [x for x in range(w) if px[x, y] == (255, 255, 255)]
x = xs[len(xs) // 2]
ys = [yy for yy in range(h) if px[x, yy] == (255, 255, 255)]
xs = [xx for xx in range(w) if px[xx, ys[len(ys) // 2]] == (255, 255, 255)]
print(min(xs), min(ys), max(xs), max(ys))
PY
)"
echo "page at $X0,$Y0 to $X1,$Y1"
W=$((X1 - X0)); H=$((Y1 - Y0)); PAGE="$((W + 1))x$((H + 1))+$X0+$Y0"

# Nothing to undo yet: the key is left alone.
key ctrl+z; check "Ctrl+Z with nothing to undo does nothing" edit.undo 0

stroke() { # a wavy stroke across the page
    xdotool mousemove $((X0 + W / 5)) $((Y0 + H / 3)) sleep 0.2 mousedown 1 sleep 0.1
    for i in $(seq 1 30); do xdotool mousemove_relative -- 12 $(( (i % 6 < 3) ? 6 : -6 )) sleep 0.01; done
    xdotool mouseup 1; sleep 0.8
}
stroke; shot drawn
same blank drawn && { echo "FAIL  the stroke didn't draw"; fail=1; } || echo "ok    a stroke drew"
key ctrl+z; check "Ctrl+Z" edit.undo 1
shot undone; same blank undone && echo "ok    Ctrl+Z took the stroke back" || { echo "FAIL  the page isn't blank after Ctrl+Z"; fail=1; }
key ctrl+shift+z; check "Ctrl+Shift+Z" edit.redo 1
shot redone; same drawn redone && echo "ok    Ctrl+Shift+Z put it back" || { echo "FAIL  the stroke isn't back after Ctrl+Shift+Z"; fail=1; }
key ctrl+z; key ctrl+y; check "Ctrl+Y" edit.redo 2
stroke; key ctrl+alt+z; check "Ctrl+Alt+Z" history.back 1
key ctrl+alt+shift+z; check "Ctrl+Alt+Shift+Z" history.forward 1

# The Edit menu's own keys, on the stroke that is there now.
key ctrl+a; check "Ctrl+A" select.all 1
key Right; check "Right arrow nudges" select.nudgeRight 1
key shift+Left; check "Shift+Left nudges ten" select.nudgeLeftMore 1
key ctrl+c; check "Ctrl+C" edit.copy 1
key ctrl+v; check "Ctrl+V" edit.paste 1
key ctrl+d; check "Ctrl+D" edit.duplicate 1
key Delete; check "Delete" edit.delete 1
key BackSpace; check "Backspace" edit.delete 1
key ctrl+z; key ctrl+z
key ctrl+a; key ctrl+x; check "Ctrl+X" edit.cut 1
key ctrl+v; check "Ctrl+V after a cut" edit.paste 2
key Escape; check "Escape" select.none 1

# The same commands from the Edit menu and the palette (the menu's rows sit where they do at this window size).
stroke
n0=$(ran edit.undo)
xdotool mousemove 204 22 click 1; sleep 0.8
shot menu
xdotool mousemove 273 62 click 1; sleep 0.8
[ "$(ran edit.undo)" = $((n0 + 1)) ] && echo "ok    Edit > Undo (edit.undo)" || { echo "FAIL  Edit > Undo didn't run"; fail=1; }
n0=$(ran edit.redo)
key ctrl+k; xdotool type --delay 60 "redo"; sleep 0.6; key Return
[ "$(ran edit.redo)" = $((n0 + 1)) ] && echo "ok    palette: Redo (edit.redo)" || { echo "FAIL  the palette's Redo didn't run"; fail=1; }

echo
[ "$fail" = 0 ] && echo "all keys reached the app" || { echo "some keys didn't"; sed -n 1,20p "$work/app.log" | grep -v "^COMMAND" | head -5; }
exit $fail
