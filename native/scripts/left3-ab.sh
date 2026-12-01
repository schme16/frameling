#!/bin/bash
# Electron | native pictures for the third round of leftovers (wip/native-left-3), on hidden X displays, never the desktop someone is using.
# Electron on the left, native on the right, in both themes:
#   tabstrip-<theme>.png    the right side at its 200 px minimum with the tabs layout: the "+N" chip and the Panels button at the bar's end
#   carry-<theme>.png       File > Export on a drawing whose clip flow has inputs, checks, Any clip arrows and fades: the lines under "What carries over"
#   pixelate.png            Pixelate with 10 px squares and with 10.5 px squares: today's picture, then ours (not themed: it is the picture)
# The gesture scenes (magnetic lasso, brush from selection, saved selections) are made by pixel-ab.sh.
# Needs dist/ (npm run build), cargo build --release -p fl-app in native/, xdotool, ImageMagick, python3.
#
#   native/scripts/left3-ab.sh <outDir>
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
out=${1:-brand/ab/native-left-3}
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
BIN=${BIN:-$root/native/target/release/frameling}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
W=1400; H=900

# The drawing with a busy clip flow, as the carry-line goldens have it.
python3 - "$root/native/goldens/export/carry-lines.json" "$work" <<'PY'
import json, sys, zipfile
d = json.load(open(sys.argv[1]))["docs"]["everything"]
d["name"] = "Hero"
json.dump(d, open(sys.argv[2] + "/flow-doc.json", "w"))
with zipfile.ZipFile(sys.argv[2] + "/flow.frameling", "w") as z:
    z.writestr("manifest.json", json.dumps({"format": "frameling", "version": 5, "app": "left3-ab", "created": "2026-12-01T00:00:00.000Z", "name": "Hero"}))
    z.writestr("doc.json", json.dumps(d))
PY

free_display() { n=${1:-230}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }

electron_shot() { # theme name stepsJson
    local theme=$1 name=$2 steps=$3
    local d; d=$(free_display 230)
    Xvfb ":$d" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & local xp=$!
    sleep 0.6
    echo "$steps" > "$work/$name.json"
    (cd "$root" && DISPLAY=:$d SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 110 npx electron scripts/shoot.cjs "$work/e-$name" "$name:cosy:$theme:$work/$name.json" >/dev/null 2>&1) || true
    kill $xp 2>/dev/null || true
}

for theme in dark light; do
    # Electron: the tab strip at its narrowest, then File > Export (MP4 is what an animation starts on).
    python3 - "$work" <<'PY'
import json, sys
w = sys.argv[1]
d = json.load(open(w + "/flow-doc.json"))
steps = [{"eval": "__frameling.prefs.set({rightSide:'tabs'}); __frameling.store().load(%s); __frameling.dock.resizeZone('right',200); true" % json.dumps(d)}, {"wait": 1500}, {"shot": "tab"}, {"eval": "__frameling.run('file.export'); true"}, {"wait": 1800}]
json.dump(steps, open(w + "/steps.json", "w"))
PY
    dn=$(free_display 230)
    Xvfb ":$dn" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & xp=$!
    sleep 0.8
    (cd "$root" && DISPLAY=:$dn SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 110 npx electron scripts/shoot.cjs "$work/e" "x:cosy:$theme:$work/steps.json" >/dev/null 2>&1) || true
    kill $xp 2>/dev/null || true

    # Native: the same drawing, the right side at 200 px with the tabs layout, then the Export window on MP4.
    printf 'pause 2\nshot tab\n' > "$work/steps-tab.sh"
    (cd "$root/native" && FRAMELING_DOCK_DEMO=right-200 SHELL_EXTRA='"rightSide":"tabs"' SIZE=${W}x${H} OUT="$work/n" FRAMELING_THEME=$theme FRAMELING_LOOK=cosy BIN="$BIN" scripts/capture.sh "$work/steps-tab.sh" "$work/flow.frameling")
    printf 'pause 2\nshot x\n' > "$work/steps-x.sh"
    (cd "$root/native" && SIZE=${W}x${H} OUT="$work/n" FRAMELING_THEME=$theme FRAMELING_LOOK=cosy BIN="$BIN" scripts/capture.sh "$work/steps-x.sh" "$work/flow.frameling" --show export:mp4)
    convert "$work/e/tab.png" -crop 210x80+1190+40 +repage -scale 300% "$work/ta.png"
    convert "$work/n/tab.png" -crop 210x80+1190+40 +repage -scale 300% "$work/tb.png"
    convert "$work/ta.png" -background '#888' -splice 8x0 "$work/tb.png" +append -bordercolor '#888' -border 3 "$out/tabstrip-$theme.png"
    convert "$work/e/x.png" -crop 880x600+260+120 +repage "$work/ca.png"
    convert "$work/n/x.png" -crop 880x600+260+120 +repage "$work/cb.png"
    convert "$work/ca.png" -background '#888' -splice 8x0 "$work/cb.png" +append -bordercolor '#888' -border 3 "$out/carry-$theme.png"
done

# Pixelate: today's picture (Chromium's canvas), then ours.
(cd "$root/native" && FL_AB_DIR="$work" cargo test -p fl-render --test vello_goldens -- --ignored ab_pictures >/dev/null 2>&1)
for n in fx-pixelate fx-pixelate-odd; do
    convert "$work/$n-electron.png" -filter point -resize 300% "$work/pa.png"
    convert "$work/$n-native.png" -filter point -resize 300% "$work/pb.png"
    convert "$work/pa.png" -background '#888' -splice 8x0 "$work/pb.png" +append -bordercolor '#888' -border 3 "$out/$n.png"
done
ls -l "$out"
