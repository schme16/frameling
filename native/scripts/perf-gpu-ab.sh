#!/bin/bash
# The Performance page's "What Frameling found" box in the Electron app and in the native one, side by side (Electron on the left), in one
# theme. Each app runs on a hidden X display of its own (never the desktop someone is using). Both draw with whichever card Vulkan or GL
# hands them on that display, so "Card memory" is whatever the system says about it. Needs `npm run build` in the repo (or a dist/ beside
# it), `cargo build -p fl-app` in native/ (or BIN=), and ImageMagick.
#
#   native/scripts/perf-gpu-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-answers-1}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; [ -n "${KEEP:-}" ] || rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-300}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DOC="$root/native/goldens/file/template-bouncing-ball.frameling"

D=$(free_display); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.6
cfg="$work/cfg"; mkdir -p "$cfg"; printf '{"showWelcome":false,"theme":"%s"}' "$theme" > "$cfg/shell.json"
(cd "$root/native" && DISPLAY=:$D FRAMELING_CONFIG_DIR="$cfg" WGPU_BACKEND=${WGPU_BACKEND:-vulkan} timeout 150 "$BIN" "$DOC" --size ${W}x${H} --theme "$theme" --prefs "performance#What Frameling found" --shot "$work/native.png" >"$work/native.log" 2>&1)

python3 - "$work" "$DOC" <<'PY'
import json, sys
work, doc = sys.argv[1:3]
ev = lambda js: {"eval": js}
steps = [{"wait": 2500}, ev("document.querySelector('[role=dialog] button, .ui-modal-close, button[aria-label=Close]')?.click()"), {"wait": 800}, ev(f"__framelingIo.openPath({json.dumps(doc)})"), {"wait": 1500},
         ev("__frameling.overlays.openPrefs('performance')"), {"wait": 2500}, {"shot": "e-perf"}]
json.dump(steps, open(f"{work}/e.json", "w"))
PY
D2=$(free_display); Xvfb ":$D2" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.6
(cd "$root" && DISPLAY=:$D2 SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 150 npx electron scripts/shoot.cjs "$work/el" "ab:cosy:$theme:$work/e.json" >"$work/electron.log" 2>&1)
cp "$work/el/"*e-perf*.png "$work/electron.png" 2>/dev/null || cp "$(ls "$work/el/"*.png | tail -1)" "$work/electron.png"
cp "$work/electron.png" "$out/perf-gpu-$theme-electron-full.png"; cp "$work/native.png" "$out/perf-gpu-$theme-native-full.png"
# Cropping is set by eye from the full pictures: CROP_E and CROP_N are WxH+X+Y.
convert "$work/electron.png" -crop ${CROP_E:-880x240+260+305} +repage "$work/e-crop.png"
convert "$work/native.png" -crop ${CROP_N:-880x240+260+322} +repage "$work/n-crop.png"
convert "$work/e-crop.png" "$work/n-crop.png" +append \
  -gravity north -background '#111' -splice 0x30 -fill white -pointsize 20 -annotate +10+4 "Electron" -annotate +890+4 "Native" "$out/perf-gpu-$theme.png"
echo "wrote $out/perf-gpu-$theme.png"
