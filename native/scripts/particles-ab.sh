#!/bin/bash
# Particles in the Electron app and in the native one, same file, side by side (Electron on the left, native on the right), in one theme,
# each on a hidden X display of its own, never the desktop someone is using:
#   particles-<theme>.mp4         H.264 (libx264, yuv420p, even size) of the showcase playing: dust, rain, snow, smoke, sparkles and
#                                 confetti at once, out along its 36 frames and back, 12 a second
#   particles-<theme>-canvas.png  the same frame in both
#   particles-<theme>-panel.png   "Add particles: Smoke" from the command palette in both: the Properties column with the Particles panel
# Needs `npm run build`, `cargo build -p fl-app` in native/ (BIN=... for another build), ffmpeg, ImageMagick, xdotool and python3.
#
#   native/scripts/particles-ab.sh <dark|light> <outDir>
set -e
theme=${1:-dark}; out=${2:-brand/ab/native-particles}
root=$(cd "$(dirname "$0")/../.." && pwd)
doc="$root/native/goldens/render/docs/particles-showcase.frameling"
BIN=${BIN:-$root/native/target/debug/frameling}
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd); work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
CW=1000; CH=900; LEN=36

# ---- the clip. Native: a picture for each step of the scrub out along the frames and back.
(cd "$root/native" && xvfb-run -a -s "-screen 0 1600x1000x24" "$BIN" "$doc" --size 1400x900 --theme "$theme" --scrub-dir "$work/native" --scrub-steps $((LEN * 2)) 2>&1 | grep -E "error|panic" || true)
# Electron: the frame set one at a time out and back, 12 a second, recorded over the canvas.
python3 - "$doc" "$work/steps.json" "$CW" "$CH" "$LEN" <<'PY'
import json, sys
doc, out, cw, ch, n = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), int(sys.argv[5])
steps = [{"eval": f"__framelingIo.openPath({json.dumps(doc)})"}, {"wait": 1500}, {"eval": "__frameling.store().setUi({frame:0})"}, {"wait": 500},
         {"rec": "play", "crop": [0, 0, cw, ch], "every": 40}]
for i in list(range(n)) + list(range(n - 2, 0, -1)) + [0, 0]:
    steps += [{"eval": f"__frameling.store().setUi({{frame:{i}}})"}, {"wait": 83}]
steps += [{"wait": 200}, {"rec": "stop"}]
json.dump(steps, open(out, "w"))
PY
(cd "$root" && SHOT_SHOW=1 SHOT_W=1400 SHOT_H=900 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/docs/record.cjs "$work/electron" "$work/steps.json" --theme "$theme" --prefs '{"showWelcome":false}' >/dev/null 2>&1)
HELP_OUT="$work" "$root/scripts/docs/encode.sh" "$work/electron/play" "e" last $CW >/dev/null
ffmpeg -y -loglevel error -framerate 12 -i "$work/native/%04d.png" -vf "crop=$CW:$CH:0:0,format=yuv420p" -c:v libx264 -preset slow -crf 22 -an "$work/n.mp4"
ffmpeg -y -loglevel error -i "$work/e.mp4" -i "$work/n.mp4" -filter_complex "[0:v]fps=12,scale=$CW:$CH,setsar=1[a];[1:v]fps=12,setsar=1[b];[a][b]hstack=inputs=2,scale=1600:-2,format=yuv420p" -c:v libx264 -preset slow -crf 22 -movflags +faststart -an "$out/particles-$theme.mp4"

# ---- the pictures. Native: the same frame, then the palette command, with the question already answered (a new layer of its own).
mkdir -p "$work/conf" "$work/shots"; printf '{"particles.where":"new-layer"}' > "$work/conf/choices.json"
printf 'key ctrl+k\ntype "Add particles: Smoke"\nkey Return\npause 2\nshot panel\n' > "$work/steps-panel.sh"
(cd "$root/native" && OUT="$work/shots" FRAMELING_CONFIG_DIR="$work/conf" FRAMELING_THEME=$theme BIN="$BIN" scripts/capture.sh "$work/steps-panel.sh" "$doc" --frame 14 >/dev/null 2>&1)
(cd "$root/native" && xvfb-run -a -s "-screen 0 1600x1000x24" "$BIN" "$doc" --shot "$work/shots/canvas.png" --size 1400x900 --theme "$theme" --frame 14 >/dev/null 2>&1)
# Electron: the same two, answering the question with OK (a new layer of their own is the usual answer).
cat > "$work/steps2.json" <<JSON
[
 {"eval": "__framelingIo.openPath(\"$doc\")"}, {"wait": 1500},
 {"eval": "__frameling.store().setUi({frame:13})"}, {"wait": 600},
 {"shot": "canvas"},
 {"eval": "__frameling.run('particles.add.smoke')"}, {"wait": 600},
 {"eval": "[...document.querySelectorAll('button')].find((b) => b.textContent.trim() === \"OK\")?.click(); true"}, {"wait": 1200},
 {"eval": "document.querySelector('[data-help=\\"particles\\"]')?.scrollIntoView({block: 'start'}); true"}, {"wait": 500},
 {"shot": "panel"}
]
JSON
(cd "$root" && SHOT_SHOW=1 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/shoot.cjs "$work/e" "e:cosy:$theme:$work/steps2.json" >/dev/null 2>&1)
for n in canvas panel; do
  src=$work/shots/$n.png; [ "$n" = canvas ] && src=$work/shots/canvas.png
  convert "$work/e/$n.png" -resize 1400x900! -gravity north -background none "$work/e-$n.png" 2>/dev/null || cp "$work/e/$n.png" "$work/e-$n.png"
  if [ "$n" = panel ]; then
    # Just the Properties column, where the Particles panel is, in each.
    convert "$work/e-$n.png" -crop 400x900+1000+0 +repage "$work/ec.png"; convert "$src" -crop 400x900+1000+0 +repage "$work/nc.png"
    convert "$work/ec.png" "$work/nc.png" +append "$out/particles-$theme-$n.png"
  else
    convert "$work/e-$n.png" "$src" +append -resize 2400x "$out/particles-$theme-$n.png"
  fi
done
ls -l "$out"/particles-$theme*
