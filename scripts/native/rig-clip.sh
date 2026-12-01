#!/bin/bash
# A short H.264 clip of a posed rig playing on the canvas (the kitchen sink's arm bending over its 24 frames), in the Electron app and the
# native one, same file, same window size, in one theme, side by side: Electron on the left, native on the right. Inside xvfb, never on the
# desktop. Needs `npm run build`, `cargo build -p fl-app` in native/, ffmpeg.
#
#   scripts/native/rig-clip.sh <dark|light> <outDir>
set -e
theme=${1:-dark}; out=${2:-native/target/rig-clip}
root=$(cd "$(dirname "$0")/../.." && pwd)
doc="$root/native/goldens/render/docs/kitchen-sink-no-effects.frameling"
mkdir -p "$out"; work=$(mktemp -d)
CW=1000; CH=900
# Native: a picture for each step of the scrub out along the 24 frames and back.
(cd "$root/native" && xvfb-run -a -s "-screen 0 1600x1000x24" target/debug/frameling "$doc" --size 1400x900 --theme "$theme" --scrub-dir "$work/native" --scrub-steps 48 2>&1 | grep -E "error|panic" || true)
# Electron: the frame set one at a time out and back, 12 a second, recorded over the canvas.
python3 - "$doc" "$work/steps.json" "$CW" "$CH" <<'PY'
import json, sys
doc, out, cw, ch = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
steps = [{"eval": f"__framelingIo.openPath({json.dumps(doc)})"}, {"wait": 1500}, {"eval": "__frameling.store().setUi({frame:0})"}, {"wait": 500},
         {"rec": "play", "crop": [0, 0, cw, ch], "every": 40}]
for i in list(range(24)) + list(range(22, 0, -1)) + [0, 0]:
    steps += [{"eval": f"__frameling.store().setUi({{frame:{i}}})"}, {"wait": 83}]
steps += [{"wait": 200}, {"rec": "stop"}]
json.dump(steps, open(out, "w"))
PY
(cd "$root" && SHOT_SHOW=1 SHOT_W=1400 SHOT_H=900 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/record.cjs "$work/electron" "$work/steps.json" --theme "$theme" --prefs '{"showWelcome":false}' >/dev/null 2>&1)
HELP_OUT="$work" "$root/scripts/docs/encode.sh" "$work/electron/play" "e" last $CW >/dev/null
ffmpeg -y -loglevel error -framerate 12 -i "$work/native/%04d.png" -vf "crop=$CW:$CH:0:0,format=yuv420p" -c:v libx264 -preset slow -crf 22 -an "$work/n.mp4"
# Side by side, Electron | native, 12 pictures a second.
ffmpeg -y -loglevel error -i "$work/e.mp4" -i "$work/n.mp4" -filter_complex "[0:v]fps=12,scale=$CW:$CH,setsar=1[a];[1:v]fps=12,setsar=1[b];[a][b]hstack=inputs=2,scale=1600:-2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/rig-$theme.mp4"
rm -rf "$work"
ls -l "$out/rig-$theme.mp4"
