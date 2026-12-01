#!/bin/bash
# A short H.264 clip of the playhead scrubbed out along the timeline and back, in the Electron app and in the native one, same file, same
# size, in one theme. Inside xvfb, never on the desktop. Needs `npm run build`, `cargo build -p fl-app` in native/, ffmpeg.
#
#   scripts/native/timeline-clip.sh <dark|light> <outDir> [file name without .frameling, default kitchen-sink-no-effects]
set -e
theme=${1:-dark}; out=${2:-native/target/timeline-clip}; doc=${3:-kitchen-sink-no-effects}
root=$(cd "$(dirname "$0")/../.." && pwd)
docs="$root/native/goldens/render/docs"
mkdir -p "$out"; work=$(mktemp -d)
W=854; H=394
# The native app: a picture for each step of the scrub, then one clip, cropped to the timeline strip.
(cd "$root/native" && xvfb-run -a -s "-screen 0 1600x1000x24" target/debug/frameling "$docs/$doc.frameling" --size ${W}x$((H + 300)) --theme "$theme" --timeline-h $H --scrub-dir "$work/native" --scrub-steps 48 2>&1 | grep -E "error|panic" || true)
ffmpeg -y -loglevel error -framerate 12 -i "$work/native/%04d.png" -vf "crop=$W:$H:0:ih-$H,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/scrub-$theme-native.mp4"
# The Electron app: a real mouse drag along the ruler, out and back, recorded over the timeline panel.
cat > "$work/steps.json" <<JSON
[
 {"eval": "__framelingIo.openPath('$docs/$doc.frameling')"},
 {"wait": 1500},
 {"rec": "scrub", "crop": [143, 439, $W, $H], "every": 60},
 {"drag": [[392, 494], [880, 494]], "steps": 24, "delay": 80},
 {"drag": [[880, 494], [392, 494]], "steps": 24, "delay": 80},
 {"rec": "stop"}
]
JSON
(cd "$root" && SHOT_SHOW=1 SHOT_W=1400 SHOT_H=900 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/record.cjs "$work/electron" "$work/steps.json" --theme "$theme" --prefs '{"showWelcome":false}' >/dev/null 2>&1)
HELP_OUT="$out" "$root/scripts/docs/encode.sh" "$work/electron/scrub" "scrub-$theme-electron" last $W >/dev/null
rm -f "$out/scrub-$theme-electron-poster.png"
rm -rf "$work"
ls -l "$out"/scrub-$theme-*.mp4
