#!/bin/bash
# The Tileset panel (with its folding sections, icon buttons and terrain colour fields) and the Export tileset window, in the Electron app and in
# the native one, side by side (Electron on the left), in one theme. Each app runs on a hidden X display of its own (never the desktop someone is
# using). Both open the same document (`native/goldens/tiles/panel-doc.frameling`: a wall, a one-way ledge, custom values and two terrains),
# with the first tile picked. Needs `npm run build` in the repo, `cargo build -p fl-app` in native/ (BIN to name another), ImageMagick.
#
#   native/scripts/tiles2-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-tiles-2}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d); echo "work: $work"
BIN=${BIN:-$root/native/target/debug/frameling}
W=${W:-1400}; H=${H:-900}
DOC=${DOC:-$root/native/goldens/tiles/panel-doc.frameling}
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; [ -n "${KEEP:-}" ] || rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-240}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }

python3 - "$DOC" "$work" <<'PY'
import base64, json, sys, zipfile
z = zipfile.ZipFile(sys.argv[1]); work = sys.argv[2]
doc = json.loads(z.read("doc.json"))
pngs = {n[len("pixels/"):-4]: base64.b64encode(z.read(n)).decode() for n in z.namelist() if n.startswith("pixels/")}
build = """(async () => {
  const doc = %s; const pngs = %s;
  for (const [id, b64] of Object.entries(pngs)) {
    const img = new Image(); img.src = 'data:image/png;base64,' + b64; await img.decode();
    const c = document.createElement('canvas'); c.width = img.width; c.height = img.height;
    const g = c.getContext('2d'); g.drawImage(img, 0, 0);
    if (doc.drawings[id]) doc.drawings[id].pixels = g.getImageData(0, 0, c.width, c.height).data;
  }
  for (const d of Object.values(doc.drawings)) if (d.kind === 'tilemap') d.cells = Uint32Array.from(d.cells);
  __frameling.dock.applyWorkspace('pixel');
  __frameling.store().load(doc);
  if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme });
  __frameling.tiles.showPanel('tileset');
  __frameling.tiles.setTileUi({ brush: 1 });
  return true;
})()""" % (json.dumps(doc), json.dumps(pngs))
open(work + "/build.js", "w").write(build)
for name, extra in (("panel", []), ("export", [{"eval": "__frameling.run('tiles.export'); true"}, {"wait": 1500}])):
    json.dump([{"wait": 1500}, {"eval": build}, {"wait": 1500}, {"eval": "__frameling.run('view.fit'); true"}] + extra + [{"wait": 90000}], open(work + "/steps-" + name + ".json", "w"))
PY

mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
shoot() { # name nativeArgs...
  local name=$1; shift
  local DA DB
  DA=$(free_display 240); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
  DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
  (cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 100 npx electron scripts/shoot.cjs "$work/electron-$name" "ab:cosy:$theme:$work/steps-$name.json" >"$work/electron-$name.log" 2>&1) & pids+=($!)
  (cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" timeout 100 "$BIN" "$DOC" --size ${W}x${H} --theme "$theme" --workspace pixel --run tiles.nextTile "$@" >"$work/native-$name.log" 2>&1) & pids+=($!)
  sleep ${SETTLE:-30}
  # The Tileset panel is a section of Properties; a click anywhere would close the export window.
  [ "$name" = panel ] && DISPLAY=:$DB xdotool mousemove 1358 75 click 1 mousemove 700 450 2>/dev/null
  sleep 3
  DISPLAY=:$DA import -window root "$work/$name-electron.png"
  DISPLAY=:$DB import -window root "$work/$name-native.png"
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; pids=(); sleep 1
}
shoot panel
shoot export --show exporttileset
for name in panel export; do
  cp "$work/$name-electron.png" "$out/$name-$theme-electron.png"; cp "$work/$name-native.png" "$out/$name-$theme-native.png"
done
convert "$out/panel-$theme-electron.png" "$out/panel-$theme-native.png" +append "$out/tileset-panel-$theme-side-by-side.png"
convert "$out/export-$theme-electron.png" "$out/export-$theme-native.png" +append "$out/export-tileset-$theme-side-by-side.png"
ls -l "$out"/*-$theme-*
