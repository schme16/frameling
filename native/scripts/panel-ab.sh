#!/bin/bash
# One Properties section in the Electron app and in the native one, side by side (Electron left, native right), in one theme: the
# Camera and Library panels. Each app runs on a hidden X display of its own (never the desktop someone is using) at the same size, the
# window scrolled to the section. Needs `npm run build` in the repo, `cargo build --release -p fl-app` in native/, xdotool, ImageMagick.
#
#   native/scripts/panel-ab.sh <camera|library> <dark|light> <outDir> <doc.json> <native-doc.frameling> [scroll clicks]
set -u
which=$1; theme=$2; out=$3; json=$4; nativedoc=$5; clicks=${6:-0}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-${CARGO_TARGET_DIR:-$root/native/target}/release/frameling}
W=${W:-1400}; H=${H:-900}
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-300}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 300); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
python3 - "$work" "$json" "$which" <<'PY'
import json, sys
work, path, which = sys.argv[1:4]
doc = json.load(open(path))
layer = {"camera": "Lc", "library": "L2"}[which]
steps = [
    {"eval": "__frameling.dock.applyWorkspace('draw'); __frameling.store().load(" + json.dumps(doc) + "); __frameling.store().setUi({ activeLayerId: '" + layer + "', frame: 0 }); __frameling.dock.showPanel('" + which + "'); true"},
    {"wait": 1500},
    {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
    {"wait": 120000},
]
json.dump(steps, open(work + "/steps.json", "w"))
PY
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 170 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >/dev/null 2>&1) & pids+=($!)
mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
(cd "$root/native" && DISPLAY=:$DB FRAMELING_CONFIG_DIR="$work/config" timeout 170 "$BIN" "$nativedoc" --size ${W}x${H} --theme "$theme" ${NATIVE_ARGS:-} >/dev/null 2>&1) & pids+=($!)
sleep 10
for d in $DA $DB; do
    w=$(DISPLAY=:$d xdotool search --onlyvisible --name 'Frameling' 2>/dev/null | head -1)
    [ -n "$w" ] && { DISPLAY=:$d xdotool windowmove "$w" 0 0 2>/dev/null; DISPLAY=:$d xdotool windowfocus --sync "$w" 2>/dev/null; }
done
sleep 1
# The native app's right panel is scrolled to the section; Electron's shows it as it opens.
DISPLAY=:$DB xdotool mousemove $((W - 220)) $((H / 2))
for i in $(seq 1 "$clicks"); do DISPLAY=:$DB xdotool click 5; sleep 0.05; done
sleep 1.2
DISPLAY=:$DA import -window root "$work/a.png"
DISPLAY=:$DB import -window root "$work/b.png"
cp "$work/a.png" "$out/$which-electron-$theme-full.png"; cp "$work/b.png" "$out/$which-native-$theme-full.png"
