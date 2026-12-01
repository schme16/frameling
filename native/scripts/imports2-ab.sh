#!/bin/bash
# Photoshop text and the other file kinds brought in, in the Electron app and in the native one, side by side: Electron on the left, native
# on the right, in one theme. Each app runs on a hidden X display of its own, never the desktop someone is using. The files are the ones the
# help pictures and the tests open. Needs `npm run build` in the repo, `cargo build -p fl-app` in native/, ImageMagick, xvfb, xdotool, node.
#
#   native/scripts/imports2-ab.sh <dark|light> <outDir> [scene ...]     (scenes: psd-text svg ora photocraft vectorcraft sheet bmp)
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-imports-2}
shift 2 2>/dev/null || shift $#
scenes=${*:-psd-text svg ora photocraft vectorcraft}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
assets=$root/scripts/docs/help/assets
fixtures=$root/test/fixtures/import
trap '[ -n "${KEEP:-}" ] || rm -rf "$work"' EXIT

file_of() {
  case $1 in
    psd-text) echo "$assets/import-text.psd";;
    svg) echo "$assets/import-logo.svg";;
    ora) echo "$assets/import-scene.ora";;
    photocraft) echo "$fixtures/test.pcraft";;
    vectorcraft) echo "$fixtures/dusk-poster.vectorcraft";;
    sheet) echo "$assets/slime-sheet.png";;
    bmp) echo "$work/swatch.bmp";;
  esac
}

# A small bitmap for the picture scene.
convert -size 96x64 gradient:'#ff6f91-#5ab8ff' -bordercolor '#1d1b26' -border 4 BMP3:"$work/swatch.bmp" 2>/dev/null

# The Electron steps: bring the file in through the page's own hooks.
FILES="{$(for s in $scenes; do printf '"%s":"%s",' "$s" "$(file_of "$s")"; done | sed 's/,$//')}" node - "$work" <<'JS'
const fs = require('fs'), path = require('path');
const [work] = process.argv.slice(2);
const w = (name, steps) => fs.writeFileSync(path.join(work, name + '.json'), JSON.stringify(steps));
const hook = { 'psd-text': 'layered', ora: 'layered', photocraft: 'layered', vectorcraft: 'vectorcraft' };
for (const [scene, file] of Object.entries(JSON.parse(process.env.FILES))) {
  const name = path.basename(file);
  let open;
  if (scene === 'svg') open = `void __framelingImport.svg(${JSON.stringify(fs.readFileSync(file, 'utf8'))}, ${JSON.stringify(name)}, false); 0`;
  else if (scene === 'sheet' || scene === 'bmp') open = `void __framelingPicture.open(${JSON.stringify(Array.from(fs.readFileSync(file)))}, ${JSON.stringify(name)}); 0`;
  else if (hook[scene]) open = `void __framelingImport.${hook[scene]}(${JSON.stringify(Array.from(fs.readFileSync(file)))}, ${JSON.stringify(name)}, false); 0`;
  else continue;
  w(scene, [{ wait: 800 }, { eval: open }, { wait: 3000 }, { shot: 'result' }]);
}
JS

# The native steps: the file comes in by name, as a double-click hands it over.
printf 'pause 5\nshot result\n' > "$work/native.sh"

for scene in $scenes; do
  file=$(file_of "$scene")
  mkdir -p "$work/e-$scene" "$work/n-$scene"
  (cd "$root" && SHOT_SHOW=1 timeout 180 xvfb-run -a -s "-screen 0 1600x1000x24" npx electron scripts/shoot.cjs "$work/e-$scene" "$scene:cosy:$theme:$work/$scene.json" > "$work/e-$scene.log" 2>&1)
  (cd "$root/native" && OUT="$work/n-$scene" FRAMELING_THEME=$theme FRAMELING_LOOK=cosy BIN=$BIN timeout 180 scripts/capture.sh "$work/native.sh" "$file" > "$work/n-$scene.log" 2>&1)
  e=$(ls "$work/e-$scene"/*result*.png 2>/dev/null | head -1); n="$work/n-$scene/result.png"
  if [ -z "$e" ] || [ ! -f "$n" ]; then echo "$scene: a side did not produce a picture (see $work)"; KEEP=1; continue; fi
  convert "$e" -resize 1400x900! "$work/l.png"; convert "$n" -resize 1400x900! "$work/r.png"
  convert \( "$work/l.png" -gravity north -background '#00000099' -fill white -pointsize 22 -splice 0x34 -annotate +0+6 'Electron (today)' \) \
          \( "$work/r.png" -gravity north -background '#00000099' -fill white -pointsize 22 -splice 0x34 -annotate +0+6 'Native' \) +append "$out/$scene-$theme.png"
done
echo "wrote to $out"
