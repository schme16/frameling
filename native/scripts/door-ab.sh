#!/bin/bash
# The Plugins page's Remote door rows in the Electron app and in the native one, side by side, switched off and switched on, in one theme.
# Electron on the left, native on the right. Each app runs on a hidden X display of its own (never the desktop someone is using). Needs
# `npm run build` in the repo (or a dist/ beside it), `cargo build -p fl-app` in native/ (or BIN=), and ImageMagick. The door really opens on
# port 47231 in the native run, so that port has to be free.
#
#   native/scripts/door-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-door-fixes}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1400; H=${H:-1250}
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; [ -n "${KEEP:-}" ] || rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-300}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DOC="$root/native/goldens/file/template-bouncing-ball.frameling"

native() { # name, feed lines
  local name=$1 feed=$2
  local cfg="$work/cfg-$name"; rm -rf "$cfg"; mkdir -p "$cfg"
  printf '{"showWelcome":false,"theme":"%s"}' "$theme" > "$cfg/shell.json"; printf '{"port": 47231}' > "$cfg/remote-door-port.json"
  printf "$feed" > "$work/feed-$name.txt"
  local D; D=$(free_display); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & local xp=$!; pids+=($xp); sleep 0.6
  (cd "$root/native" && DISPLAY=:$D FRAMELING_CONFIG_DIR="$cfg" timeout 120 "$BIN" "$DOC" --size ${W}x${H} --theme "$theme" --prefs "plugins#What the remote door has done" --cmd-file "$work/feed-$name.txt" --shot "$work/native-$name.png" >"$work/native-$name.log" 2>&1)
  kill $xp 2>/dev/null
}
native off ''
native on 'run remote.toggle\n'

python3 - "$work" "$DOC" <<'PY'
import json, sys
work, doc = sys.argv[1:3]
ev = lambda js: {"eval": js}
start = [{"wait": 2500}, ev("document.querySelector('[role=dialog] button, .ui-modal-close, button[aria-label=Close]')?.click()"), {"wait": 800}, ev(f"__framelingIo.openPath({json.dumps(doc)})"), {"wait": 1500}, ev("__frameling.overlays.openPrefs('plugins')"), {"wait": 1200}]
show = [ev("document.querySelector('[data-testid=\"remote.prefs\"]').scrollIntoView({block:'start'})"), {"wait": 600}]
on = [ev("document.querySelector('[data-testid=\"remote.switch\"]').click()"), {"wait": 1500}]
json.dump(start + show + [{"shot": "e-off"}], open(f"{work}/e-off.json", "w"))
json.dump(start + show + on + show + [{"shot": "e-on"}], open(f"{work}/e-on.json", "w"))
PY
for n in off on; do
  D=$(free_display); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & xp=$!; pids+=($xp); sleep 0.6
  (cd "$root" && DISPLAY=:$D SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 150 npx electron scripts/shoot.cjs "$work/el-$n" "ab:cosy:$theme:$work/e-$n.json" >"$work/electron-$n.log" 2>&1)
  kill $xp 2>/dev/null
  cp "$work/el-$n/"*e-$n*.png "$work/electron-$n.png" 2>/dev/null || cp "$(ls "$work/el-$n/"*.png | tail -1)" "$work/electron-$n.png"
done

for n in off on; do
  # Each cropped to the Preferences window, where the Remote door rows are (the native page is scrolled to the log row, which glows).
  convert "$work/electron-$n.png" -crop 950x720+240+300 +repage "$work/e-crop.png"
  convert "$work/native-$n.png" -crop 950x720+240+270 +repage "$work/n-crop.png"
  convert "$work/e-crop.png" "$work/n-crop.png" +append \
    -gravity north -background '#111' -splice 0x30 -fill white -pointsize 20 -annotate +10+4 "Electron" -annotate +960+4 "Native" "$out/remote-door-$n-$theme.png"
done
echo "wrote $out"
