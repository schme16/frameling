#!/bin/bash
# Typing through a real input method into the native app, as far as a hidden X display goes: ibus runs on a private session bus and
# display, its built-in engine takes Ctrl+Shift+U and a hex code (the way a person types a letter by its code), and the app is told to
# use it (XMODIFIERS=@im=ibus). xdotool sends the keys. Shows the half-typed word (preedit) while it is composing, and the letter after.
#
# Result on this machine: ibus 1.5.29 and its simple engine start, but the app did not take the composing keys (no window manager on
# the display, so no input-context focus reaches it): the letters came through plainly. So this shows the harness, not a verdict.
#
#   native/scripts/text-ime-check.sh <doc.frameling> <outDir> <x> <y>      (x y: where to click with the Text tool, window pixels)
set -u
doc=$1; out=$2; cx=$3; cy=$4
root=$(cd "$(dirname "$0")/../.." && pwd)
BIN=${BIN:-$root/native/target/debug/frameling}
mkdir -p "$out"
inner=$(mktemp)
cat > "$inner" <<INNER
set -u
W=1400; H=900
n=190; while [ -e "/tmp/.X11-unix/X\$n" ] || [ -e "/tmp/.X\$n-lock" ]; do n=\$((n + 1)); done
Xvfb ":\$n" -screen 0 \${W}x\${H}x24 -nolisten tcp >/dev/null 2>&1 & xp=\$!
work=\$(mktemp -d)
trap 'kill \$ap \$ip 2>/dev/null; kill \$xp 2>/dev/null; rm -rf "\$work"' EXIT
sleep 0.5
export DISPLAY=:\$n XMODIFIERS=@im=ibus GTK_IM_MODULE=ibus QT_IM_MODULE=ibus
ibus-daemon -rx >/dev/null 2>&1 & ip=\$!
sleep 3
ibus engine xkb:us::eng >/dev/null 2>&1
mkdir -p "\$work/config"; printf '{"showWelcome":false}' > "\$work/config/shell.json"
FRAMELING_CONFIG_DIR="\$work/config" "$BIN" "$doc" --size \${W}x\${H} --theme dark >/dev/null 2>&1 & ap=\$!
sleep 9
w=\$(xdotool search --onlyvisible --name 'Frameling' 2>/dev/null | head -1)
xdotool windowmove "\$w" 0 0; xdotool windowfocus --sync "\$w"; sleep 1
xdotool mousemove 195 817 click 1; sleep 0.4
xdotool key t; sleep 0.3
xdotool mousemove $cx $cy click 1; sleep 0.8
xdotool type --delay 80 "ab"; sleep 0.4
xdotool key ctrl+shift+u; sleep 0.3
xdotool type --delay 120 "e9"; sleep 0.8
import -window root "$out/composing.png"
xdotool key space; sleep 0.8
import -window root "$out/committed.png"
xdotool key Escape; sleep 0.5
echo "ibus engine: \$(ibus engine 2>&1)"
INNER
dbus-run-session -- bash "$inner"
rm -f "$inner"
