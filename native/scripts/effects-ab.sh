#!/bin/bash
# An animated effects drawing played in the Electron app and in the native one, side by side: an H.264 clip (Electron on the left, native
# on the right, even sizes) and a picture of the middle, in one theme. Each app runs on a hidden X display of its own, never the desktop
# someone is using, and is told to play by clicking its Play button, the real way a pointer reaches a window. The drawing is made by
# test/native/effectsAb.gen.test.ts (NATIVE_AB=1). Needs `npm run build` in the repo, `cargo build -p fl-app` (or --release, set BIN) in
# native/, ffmpeg, ImageMagick and xdotool.
#
#   native/scripts/effects-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-effects}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/release/frameling}
[ -x "$BIN" ] || BIN=$root/native/target/debug/frameling
DOC=${DOC:-$root/native/target/effects-ab/effects.frameling}
W=1400; H=900; SECONDS_REC=${SECONDS_REC:-4.5}
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; [ -n "${KEEP:-}" ] || rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-190}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 190); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5

# Electron on A: the drawing open, stopped at the first frame.
cat > "$work/steps.json" <<JSON
[
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
 {"eval": "__framelingIo.openPath('$DOC')"},
 {"wait": 1800},
 {"wait": 120000}
]
JSON
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 140 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >"$work/electron.log" 2>&1) & pids+=($!)
# Native on B.
mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" WGPU_BACKEND=${WGPU_BACKEND:-vulkan} timeout 140 "$BIN" "$DOC" --size ${W}x${H} --theme "$theme" >"$work/native.log" 2>&1) & pids+=($!)
sleep 9
DISPLAY=:$DA import -window root "$work/a-start.png"
DISPLAY=:$DB import -window root "$work/b-start.png"
if [ -n "${PROBE:-}" ]; then cp "$work"/a-start.png "$work"/b-start.png "$out/"; echo probe; exit 0; fi

# Where the picture sits in each window (the same in both themes): Electron at 90 percent, the native app fitted. Both are cut to their
# canvas and scaled to the drawing's own size, so the two sides are the same size. CROP_A and CROP_B are "x y w h".
read -r ax ay aw ah <<< "${CROP_A:-316 113 573 359}"
read -r bx by bw bh <<< "${CROP_B:-188 96 764 478}"
cw=640; ch=400

rec() { ffmpeg -y -loglevel error -f x11grab -draw_mouse 0 -framerate 30 -video_size ${W}x${H} -i ":$1+0,0" -t "$SECONDS_REC" -c:v libx264 -preset veryfast -crf 16 -pix_fmt yuv420p "$2" >/dev/null 2>&1 </dev/null & echo $!; }
RA=$(rec $DA "$work/a.mp4"); RB=$(rec $DB "$work/b.mp4")
sleep 0.4
# The Play button of each (the Electron app asks what a tap of Space does the first time, so the button it is).
DISPLAY=:$DA xdotool mousemove ${PLAY_A:-255 581} click 1 mousemove 700 760 & XA=$!
DISPLAY=:$DB xdotool mousemove ${PLAY_B:-234 687} click 1 mousemove 700 760 & XB=$!
wait $XA $XB
sleep 2.2
DISPLAY=:$DA import -window root "$work/a-mid.png"; DISPLAY=:$DB import -window root "$work/b-mid.png"
while kill -0 $RA 2>/dev/null || kill -0 $RB 2>/dev/null; do sleep 0.2; done
ffmpeg -y -loglevel error -i "$work/a.mp4" -i "$work/b.mp4" -filter_complex "[0:v]crop=$aw:$ah:$ax:$ay,scale=$cw:$ch:flags=lanczos[a];[1:v]crop=$bw:$bh:$bx:$by,scale=$cw:$ch:flags=lanczos[b];[a][b]hstack=inputs=2,format=yuv420p" -c:v libx264 -preset slow -crf 20 -movflags +faststart -an "$out/animated-effects-$theme-side-by-side.mp4"
convert "$work/a-mid.png" -crop ${aw}x${ah}+$ax+$ay +repage -filter Lanczos -resize ${cw}x${ch}! "$work/ca.png"; convert "$work/b-mid.png" -crop ${bw}x${bh}+$bx+$by +repage -filter Lanczos -resize ${cw}x${ch}! "$work/cb.png"
convert "$work/ca.png" "$work/cb.png" +append "$out/animated-effects-$theme-middle.png"
# The whole windows too, for the panel.
convert "$work/a-mid.png" "$work/b-mid.png" +append -resize 50% "$out/animated-effects-$theme-windows.png"
ls -l "$out"/animated-effects-$theme-*
