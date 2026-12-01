#!/bin/bash
# Plugins and Scripts in the Electron app and in the native one, side by side: the plugin manager, a plugin running (its panel and its guide on
# the canvas), the question asked before a plugin comes in, and the Scripts panel, in one theme. Electron on the left, native on the right. Each app
# runs on a hidden X display of its own (never the desktop someone is using). Needs `npm run build` in the repo, `cargo build -p fl-app` in native/
# (or BIN=), ImageMagick, zip, and python3.
#
#   native/scripts/plugins-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-plugins}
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
for n in drawing-guides flip-every-other-frame layer-fader export-report star-kit; do
  (cd "$root/plugins/examples/$n" && rm -f "$work/$n.zip" && zip -q "$work/$n.zip" manifest.json main.js)
done
BEAT='// Put a marker every 12 frames, named Beat 1, Beat 2 and so on
const doc = await frameling.document.get();
const every = 12;
const changes = [];
for (let frame = 0; frame < doc.length; frame += every) {
  changes.push({ op: "addMarker", frame, name: "Beat " + (frame / every + 1) });
}
await frameling.document.edit("Beats", changes);
console.log("Added " + changes.length + " markers.");
'

# ---------------------------------------------------------------- native
native() { # name, demo steps, extra args...
  local name=$1 steps=$2; shift 2
  local cfg="$work/cfg-$name"; rm -rf "$cfg"; mkdir -p "$cfg"; printf '{"showWelcome":false}' > "$cfg/shell.json"
  if [ "$name" = scripts ]; then
    python3 - "$cfg" "$BEAT" <<'PY'
import json, sys
json.dump([{"id": "sbeat1", "name": "A marker every 12 frames", "code": sys.argv[2], "reviewed": True}], open(sys.argv[1] + "/scripts.json", "w"))
PY
  fi
  local D; D=$(free_display); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & local xp=$!; pids+=($xp); sleep 0.6
  (cd "$root/native" && DISPLAY=:$D FRAMELING_CONFIG_DIR="$cfg" FRAMELING_PLUGIN_DEMO="$steps" timeout 120 "$BIN" "$DOC" --size ${W}x${H} --theme "$theme" "$@" --shot "$work/native-$name.png" >"$work/native-$name.log" 2>&1)
  kill $xp 2>/dev/null
}
Z=$work
native approval "install:$Z/drawing-guides.zip,wait:700" 
native manager "install:$Z/drawing-guides.zip,wait:300,answer:allow,install:$Z/flip-every-other-frame.zip,wait:300,answer:allow,install:$Z/layer-fader.zip,wait:300,answer:allow,install:$Z/export-report.zip,wait:300,answer:allow,install:$Z/star-kit.zip,wait:300,answer:without,wait:6500" --prefs plugins
native running "install:$Z/drawing-guides.zip,wait:300,answer:allow,panel:drawing-guides,wait:1500"
native scripts "scripts,wait:500,script:A marker every 12 frames:run,wait:1500"

# ---------------------------------------------------------------- Electron
python3 - "$root" "$work" "$DOC" "$BEAT" <<'PY'
import json, sys
root, work, doc, beat = sys.argv[1:5]
def ex(n): return {f: open(f"{root}/plugins/examples/{n}/{f}").read() for f in ("manifest.json", "main.js")}
def ev(js): return {"eval": js}
def inst(n): return [ev("void __framelingPlugins.install(" + json.dumps(ex(n)) + ")"), {"wait": 700}]
switches = "(()=>{document.querySelectorAll('.plugin-approve-net .ui-switch').forEach(b=>b.click());setTimeout(()=>document.querySelector('.plugin-approve .ui-btn-primary').click(),150)})()"
approve = [ev(switches), {"wait": 600}]
plain = [ev("document.querySelector('.plugin-approve .ui-btn-primary').click()"), {"wait": 600}]
start = [{"wait": 2500}, ev("document.querySelector('[role=dialog] button, .ui-modal-close, button[aria-label=Close]')?.click()"), {"wait": 800}, ev(f"__framelingIo.openPath({json.dumps(doc)})"), {"wait": 1500}]
scenes = {
  "approval": start + inst("drawing-guides") + [{"shot": "e-approval"}],
  "manager": start + inst("drawing-guides") + approve + inst("flip-every-other-frame") + approve + inst("layer-fader") + approve + inst("export-report") + approve + inst("star-kit") + plain + [ev("__frameling.run('plugins.manage')"), {"wait": 1200}, {"shot": "e-manager"}],
  "running": start + inst("drawing-guides") + approve + [ev("__frameling.run('view.panel.plugin.drawing-guides.guides')"), {"wait": 1500}, {"shot": "e-running"}],
  "scripts": start + [ev("(async()=>{const s=await __framelingScripts.make('A marker every 12 frames', " + json.dumps(beat) + "); __framelingScripts.open(s.id); __frameling.run('scripts.open'); await new Promise(r=>setTimeout(r,500)); await __framelingScripts.run(s.id);})()"), {"wait": 1800}, {"shot": "e-scripts"}],
}
for k, v in scenes.items(): json.dump(v, open(f"{work}/e-{k}.json", "w"))
PY
for n in approval manager running scripts; do
  D=$(free_display); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & xp=$!; pids+=($xp); sleep 0.6
  (cd "$root" && DISPLAY=:$D SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 150 npx electron scripts/shoot.cjs "$work/el-$n" "ab:cosy:$theme:$work/e-$n.json" >"$work/electron-$n.log" 2>&1)
  kill $xp 2>/dev/null
  cp "$work/el-$n/"*e-$n*.png "$work/electron-$n.png" 2>/dev/null || cp "$(ls "$work/el-$n/"*.png | tail -1)" "$work/electron-$n.png"
done

# ---------------------------------------------------------------- side by side
for n in approval manager running scripts; do
  convert "$work/electron-$n.png" "$work/native-$n.png" -resize ${W}x${H}! -background '#222' -splice 0x0 \
    \( -size ${W}x28 xc:'#111' -fill white -pointsize 18 -gravity west -annotate +10+0 "Electron" \) \( -size ${W}x28 xc:'#111' -fill white -pointsize 18 -gravity west -annotate +10+0 "Native" \) 2>/dev/null
  convert \( "$work/electron-$n.png" -resize ${W}x${H}! \) \( "$work/native-$n.png" -resize ${W}x${H}! \) +append \
    -gravity north -background '#111' -splice 0x30 -fill white -pointsize 20 -annotate +10+4 "Electron" -annotate +$((W+10))+4 "Native" "$out/$n-$theme.png"
done
echo "wrote $out"
