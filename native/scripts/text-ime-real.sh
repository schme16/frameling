#!/bin/bash
# Typing through a real input method into the native app, on a hidden display of its own: Xvfb, a minimal window manager (ime/mini-wm.py,
# which gives the window the keyboard focus, as a real one does and a bare display does not), ibus with its XIM server, and a small test
# engine (ime/test-engine.py) that composes words: "nihon" shows underlined while you type it, Space turns it into Japanese. xdotool
# sends the keys. Takes a picture while composing and one after, and says what it saw.
#
#   native/scripts/text-ime-real.sh <outDir> [theme]
#
# IME_VIDEO=<file.mp4> also records the whole run (H.264). Needs ibus (ibus-daemon), python3 with gi and Xlib, xdotool, ImageMagick (import), Xvfb, dbus-run-session, and the native app built
# (BIN=, default native/target/debug/frameling). Only what this script starts is stopped.
set -u
out=${1:?an output folder}; theme=${2:-dark}
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
BIN=${BIN:-$root/native/target/debug/frameling}
mkdir -p "$out"; out=$(cd "$out" && pwd)
inner=$(mktemp)
cat > "$inner" <<INNER
set -u
W=1400; H=900
pids=()
n=200; while [ -e "/tmp/.X11-unix/X\$n" ] || [ -e "/tmp/.X\$n-lock" ]; do n=\$((n + 1)); done
Xvfb ":\$n" -screen 0 \${W}x\${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=(\$!)
work=\$(mktemp -d)
trap 'for p in "\${pids[@]}"; do kill "\$p" 2>/dev/null; done; rm -rf "\$work"' EXIT
sleep 0.6
export DISPLAY=:\$n XMODIFIERS=@im=ibus GTK_IM_MODULE=ibus QT_IM_MODULE=ibus LC_ALL=C.UTF-8
python3 "$here/ime/mini-wm.py" >/dev/null 2>&1 & pids+=(\$!)
ibus-daemon -rxs -p disable >/dev/null 2>&1 & pids+=(\$!)
sleep 3
FRAMELING_IME_LOG="$out/engine.log" python3 "$here/ime/test-engine.py" >/dev/null 2>&1 & pids+=(\$!)
sleep 2
ibus engine frameling-test >/dev/null 2>&1
echo "ibus engine: \$(ibus engine 2>&1)"
mkdir -p "\$work/blank" "\$work/config"
cat > "\$work/blank/doc.json" <<JSON
{"format":"frameling","version":5,"lineage":true,"id":"d_blank","name":"Untitled","width":1280,"height":720,"fps":12,"length":24,"background":"#ffffff","layers":[{"id":"l1","name":"Layer 1","kind":"vector","visible":true,"locked":false,"opacity":1,"cels":[]}],"drawings":{},"clips":[],"markers":[],"swatches":[]}
JSON
printf '{"format":"frameling","version":5,"app":"ime","created":"2026-12-01T00:00:00.000Z","name":"Blank"}' > "\$work/blank/manifest.json"
(cd "\$work/blank" && zip -q ../blank.frameling manifest.json doc.json)
printf '{"showWelcome":false}' > "\$work/config/shell.json"
FL_IME_TRACE=1 FRAMELING_CONFIG_DIR="\$work/config" "$BIN" "\$work/blank.frameling" --size \${W}x\${H} --theme $theme >"$out/app.log" 2>&1 & pids+=(\$!)
sleep 9
w=\$(xdotool search --onlyvisible --name 'Frameling' 2>/dev/null | head -1)
echo "window: \$w, focused: \$(xdotool getwindowfocus 2>&1)"
[ -n "${IME_XTRACE:-}" ] && { python3 "${IME_XTRACE:-}" "\$w" > "$out/xtrace.log" 2>&1 & pids+=(\$!); }
video="${IME_VIDEO:-}"
if [ -n "\$video" ]; then
  ffmpeg -loglevel error -y -f x11grab -framerate 15 -video_size \${W}x\${H} -i ":\$n" -c:v libx264 -preset veryfast -crf 23 -pix_fmt yuv420p "\$video" </dev/null & ffpid=\$!
  pids+=(\$ffpid)
fi
xdotool windowmove "\$w" 0 0; sleep 0.5
xdotool windowfocus --sync "\$w"; sleep 0.5
xdotool mousemove 700 400 click 1; sleep 0.4
xdotool key t; sleep 0.4
xdotool mousemove 500 350 click 1; sleep 0.8
xdotool type --delay 90 "nihon"; sleep 0.8
import -window root "$out/ime-composing-$theme.png"
xdotool key space; sleep 0.8
import -window root "$out/ime-committed-$theme.png"
xdotool type --delay 90 "sushi"; sleep 0.5
xdotool key space; sleep 0.8
import -window root "$out/ime-two-words-$theme.png"
xdotool key Escape; sleep 0.6
xdotool key ctrl+k; sleep 1
xdotool type --delay 90 "nihon"; sleep 0.8
import -window root "$out/ime-palette-composing-$theme.png"
xdotool key space; sleep 0.8
import -window root "$out/ime-palette-committed-$theme.png"
xdotool key Escape; sleep 0.8
if [ -n "\$video" ]; then kill -INT \$ffpid; wait \$ffpid 2>/dev/null; fi
INNER
dbus-run-session -- bash "$inner"
rm -f "$inner"
# What the engine saw: it commits a word each time Space ends one, and when the app's input context loses focus it hears "focus out" and
# empties the word being composed (the line says what was in it). So no focus out may land on a half-typed word, and the words must come
# out whole: nihon becomes Japanese in the Text tool and again in the palette.
log="$out/engine.log"
lost=$(grep -c "focus out '[a-z]" "$log")
commits=$(grep -c ' commit 日本' "$log")
echo "words lost to a focus out: $lost; nihon turned into Japanese $commits times (2 wanted: in the Text tool and in the palette)"
grep ' commit ' "$log" | sed 's/^[0-9.]* //' | tr '\n' ' '; echo
if [ "$lost" = 0 ] && [ "$commits" -ge 2 ]; then echo "PASS: the input method composes without being reset"; else echo "FAIL: the input method was reset while composing"; exit 1; fi
