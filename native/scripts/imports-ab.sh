#!/bin/bash
# Importing a Photoshop file, an Aseprite file and a video, in the Electron app and in the native one, side by side: Electron on the left,
# native on the right, in one theme. Each app runs on a hidden X display of its own, never the desktop someone is using. The files are the
# ones the help pictures open (scripts/docs/help/assets). Needs `npm run build` in the repo, `cargo build -p fl-app` in native/, ImageMagick,
# xvfb, xdotool and node.
#
#   native/scripts/imports-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-imports}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
assets=$root/scripts/docs/help/assets
trap '[ -n "${KEEP:-}" ] || rm -rf "$work"' EXIT

# The Electron steps: bring the file in through the page's own hooks (and, for the video, press the window's own buttons).
node - "$assets" "$work" <<'JS'
const fs = require('fs'), path = require('path');
const [assets, work] = process.argv.slice(2);
const bytes = (f) => JSON.stringify(Array.from(fs.readFileSync(path.join(assets, f))));
const click = (tid) => `document.querySelector('[data-testid="${tid}"]').click()`;
const w = (name, steps) => fs.writeFileSync(path.join(work, name + '.json'), JSON.stringify(steps));
w('psd', [{ wait: 800 }, { eval: `void __framelingImport.layered(${bytes('import-scene.psd')}, 'import-scene.psd', false); 0` }, { wait: 2500 }, { shot: 'result' }]);
w('aseprite', [{ wait: 800 }, { eval: `__framelingAseprite.open(${bytes('slime-bounce.aseprite')}, 'slime-bounce.aseprite'); 0` }, { wait: 2500 }, { shot: 'result' }]);
w('video', [{ wait: 800 }, { eval: `void __framelingImport.video(${bytes('reference-walk.mp4')}, 'reference-walk.mp4'); 0` }, { wait: 3000 }, { eval: `${click('video.asPixel')}; 0` }, { wait: 600 }, { shot: 'dialog' }, { eval: `${click('video.go')}; 0` }, { wait: 4000 }, { shot: 'result' }]);
JS

# The native steps: the file comes in by name, as a double-click hands it over.
cat > "$work/native-wait.sh" <<'EOF2'
pause 4
shot result
EOF2
cat > "$work/native-video.sh" <<'EOF2'
pause 4
shot dialog
click 1051 675
pause 6
shot result
EOF2

for scene in psd aseprite video; do
  case $scene in psd) file=import-scene.psd;; aseprite) file=slime-bounce.aseprite;; video) file=reference-walk.mp4;; esac
  mkdir -p "$work/e-$scene" "$work/n-$scene"
  # Electron.
  (cd "$root" && SHOT_SHOW=1 timeout 180 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/shoot.cjs "$work/e-$scene" "$scene:cosy:$theme:$work/$scene.json" > "$work/e-$scene.log" 2>&1)
  # Native.
  steps=$work/native-wait.sh; [ $scene = video ] && steps=$work/native-video.sh
  (cd "$root/native" && OUT="$work/n-$scene" FRAMELING_THEME=$theme FRAMELING_LOOK=cosy BIN=$BIN timeout 180 scripts/capture.sh "$steps" "$assets/$file" > "$work/n-$scene.log" 2>&1)
  for shot in result dialog; do
    e=$(ls "$work/e-$scene"/*"$shot"*.png 2>/dev/null | head -1); n="$work/n-$scene/$shot.png"
    [ -n "$e" ] && [ -f "$n" ] || continue
    name=$scene-$theme; [ $shot = dialog ] && name=$scene-dialog-$theme
    convert "$e" -resize 1400x900! "$work/l.png"; convert "$n" -resize 1400x900! "$work/r.png"
    convert \( "$work/l.png" -gravity north -background '#00000099' -fill white -pointsize 22 -splice 0x34 -annotate +0+6 'Electron (today)' \) \
            \( "$work/r.png" -gravity north -background '#00000099' -fill white -pointsize 22 -splice 0x34 -annotate +0+6 'Native' \) +append "$out/$name.png"
  done
done
echo "wrote to $out"
