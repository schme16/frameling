#!/bin/bash
# What the plugins and quests passes left, in the Electron app and in the native one, side by side (Electron on the left), in one theme:
# the Plugins page in its cards, a plugin's tool and its shape in Properties, a plugin's own Export window, the rings round the example card and
# the export format card, what Show me does for pixel painting, and Quill's first-run hello. Each app runs on a hidden X display of its own (never
# the desktop someone is using). Needs `npm run build` in the repo, `cargo build -p fl-app` in native/ (or BIN=), ImageMagick, xdotool, ffmpeg,
# zip and python3.
#
#   native/scripts/pq-left-ab.sh <dark|light> <outDir> [scene ...]
#
# Scenes: manager export shape rings showme hello (all of them when none are named).
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-pq-left}; shift 2 2>/dev/null
scenes=${*:-manager export shape rings showme hello}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
W=1400; H=900
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; [ -n "${KEEP:-}" ] || rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-400}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DOC="$root/native/goldens/file/template-bouncing-ball.frameling"
for n in drawing-guides flip-every-other-frame layer-fader export-report star-kit contact-sheet; do
  (cd "$root/plugins/examples/$n" && rm -f "$work/$n.zip" && zip -q "$work/$n.zip" manifest.json main.js)
done
want() { case " $scenes " in *" $1 "*) return 0 ;; *) return 1 ;; esac; }
side() { convert "$work/$1-a.png" "$work/$1-b.png" +append "$out/$1-$theme-side-by-side.png"; }

# ---------------------------------------------------------------- native: a picture from the app's own --shot
native() { # name, plugin demo steps, then the app's own arguments
  local name=$1 steps=$2; shift 2
  local cfg="$work/cfg-$name"; rm -rf "$cfg"; mkdir -p "$cfg"; printf '{"showWelcome":false,"onboarded":true}' > "$cfg/shell.json"
  local D; D=$(free_display); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & local xp=$!; pids+=($xp); sleep 0.6
  (cd "$root/native" && DISPLAY=:$D FRAMELING_CONFIG_DIR="$cfg" FRAMELING_PLUGIN_DEMO="$steps" timeout 120 "$BIN" "$DOC" --size ${W}x${H} --theme "$theme" "$@" --shot "$work/$name-b.png" >"$work/native-$name.log" 2>&1)
  kill $xp 2>/dev/null
}
# ---------------------------------------------------------------- native: a live run with a picture taken by hand after some clicks
live() { # name, plugin demo steps, seconds to wait, a command run on the display (xdotool lines), then env for the app
  local name=$1 steps=$2 wait=$3 clicks=$4; shift 4
  local cfg="$work/cfg-$name"; rm -rf "$cfg"; mkdir -p "$cfg"; printf '{"theme":"%s","look":"cosy","showWelcome":false,"onboarded":true}' "$theme" > "$cfg/shell.json"
  local D; D=$(free_display); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & local xp=$!; pids+=($xp); sleep 0.6
  (cd "$root/native" && env "$@" DISPLAY=:$D FRAMELING_PLUGIN_DEMO="$steps" FRAMELING_WINDOW=${W}x${H} FRAMELING_CONFIG_DIR="$cfg" timeout 90 "$BIN" ${NODOC-"$DOC"} ${APPARGS:-} >"$work/native-$name.log" 2>&1) & local ap=$!; pids+=($ap)
  local WIN=""; for _ in $(seq 1 60); do WIN=$(DISPLAY=:$D xdotool search --name 'Frameling$' 2>/dev/null | head -1); [ -n "$WIN" ] && break; sleep 0.3; done
  [ -n "$WIN" ] && DISPLAY=:$D xdotool windowmove "$WIN" 0 0 windowsize "$WIN" $W $H
  sleep "$wait"
  [ -n "$clicks" ] && (export DISPLAY=:$D; eval "$clicks")
  sleep 1.2
  ffmpeg -y -loglevel error -f x11grab -draw_mouse 1 -video_size ${W}x${H} -i ":$D+0,0" -frames:v 1 "$work/$name-b.png" </dev/null
  kill $ap $xp 2>/dev/null; sleep 0.4
}

# ---------------------------------------------------------------- Electron
python3 - "$root" "$work" "$DOC" <<'PY'
import json, sys
root, work, doc = sys.argv[1:4]
def ex(n): return {f: open(f"{root}/plugins/examples/{n}/{f}").read() for f in ("manifest.json", "main.js")}
def ev(js): return {"eval": js}
def inst(n): return [ev("void __framelingPlugins.install(" + json.dumps(ex(n)) + ")"), {"wait": 700}]
switches = "(()=>{document.querySelectorAll('.plugin-approve-net .ui-switch').forEach(b=>b.click());setTimeout(()=>document.querySelector('.plugin-approve .ui-btn-primary').click(),150)})()"
approve = [ev(switches), {"wait": 600}]
plain = [ev("document.querySelector('.plugin-approve .ui-btn-primary').click()"), {"wait": 600}]
start = [{"wait": 2500}, ev("document.querySelector('[role=dialog] button, .ui-modal-close, button[aria-label=Close]')?.click()"), {"wait": 800}, ev(f"__framelingIo.openPath({json.dumps(doc)})"), {"wait": 1500}]
# A press and a release on the canvas, the way a pen makes them.
click = lambda x, y: ev("(()=>{const c=document.querySelector('.cv-root canvas')||document.querySelector('.cv-root');const r=c.getBoundingClientRect();const o={clientX:r.left+%d,clientY:r.top+%d,pointerId:1,pointerType:'mouse',button:0,buttons:1,bubbles:true,isPrimary:true,pressure:0.5};c.dispatchEvent(new PointerEvent('pointermove',{...o,buttons:0}));c.dispatchEvent(new PointerEvent('pointerdown',o));c.dispatchEvent(new PointerEvent('pointerup',{...o,buttons:0}));})()" % (x, y))
scenes = {
  "manager": start + inst("drawing-guides") + approve + inst("flip-every-other-frame") + approve + inst("layer-fader") + approve + inst("export-report") + approve + inst("star-kit") + plain + [ev("__frameling.run('plugins.manage')"), {"wait": 1200}, {"shot": "e-manager"}],
  "export": start + inst("export-report") + approve + [ev("__frameling.run('plugin.export-report.export.report')"), {"wait": 1200}, {"shot": "e-export"}],
  "shape": start + inst("star-kit") + approve + [ev("__frameling.store().setUi({tool:'plugin.star-kit.tool.stamp'}); true"), {"wait": 900}, click(360, 240), {"wait": 1200}, {"shot": "e-shape"}],
  "rings": start + [ev("window.__frameling.overlays.closeSheet(); true"), {"wait": 500}, ev("window.__frameling.quests.start('bouncing-ball'); true"), {"wait": 2500}, {"shot": "e-rings"}],
  "rings2": start + [ev("window.__frameling.overlays.closeSheet(); true"), {"wait": 500}, ev("window.__frameling.quests.start('share-it'); true"), {"wait": 800}, ev("__frameling.run('file.export'); true"), {"wait": 6500}, {"shot": "e-rings2"}],
  "showme": start + [ev("window.__frameling.overlays.closeSheet(); true"), {"wait": 500}, ev("window.__frameling.quests.start('pixel-pal'); true"), {"wait": 3500}, ev("[...document.querySelectorAll('.qb button')].find(b=>/show me/i.test(b.textContent||''))?.click(); true"), {"wait": 1500}, {"shot": "e-showme"}],
  "hello": [{"wait": 2500}, ev("document.querySelector('[role=dialog] button, .ui-modal-close, button[aria-label=Close]')?.click()"), {"wait": 800}, ev("__frameling.run('help.meetQuill'); true"), {"wait": 3500}, {"shot": "e-hello"}, ev("document.querySelector('.ob-next')?.click(); true"), {"wait": 1800}, {"shot": "e-make"}, ev("document.querySelectorAll('.ob-card')[1]?.click(); true"), {"wait": 600}, ev("for (let i=0;i<3;i++) document.querySelector('.ob-next')?.click(); true"), {"wait": 1800}, {"shot": "e-done"}],
}
for k, v in scenes.items(): json.dump(v, open(f"{work}/e-{k}.json", "w"))
PY
electron() { # scene, shot name (default e-<scene>), output name
  local n=$1 shot=${2:-e-$1}
  local D; D=$(free_display); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & local xp=$!; pids+=($xp); sleep 0.6
  rm -rf "$work/el-$n"
  (cd "$root" && DISPLAY=:$D SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H timeout 150 npx electron scripts/shoot.cjs "$work/el-$n" "ab:cosy:$theme:$work/e-$n.json" >"$work/electron-$n.log" 2>&1)
  kill $xp 2>/dev/null
}
pick() { # scene, shot name, output name
  local f; f=$(ls "$work/el-$1/"*"$2"*.png 2>/dev/null | head -1)
  [ -n "$f" ] && cp "$f" "$work/$3-a.png" || echo "no Electron picture for $1 $2" >&2
}

if want manager; then
  native manager "install:$work/drawing-guides.zip,wait:300,answer:allow,install:$work/flip-every-other-frame.zip,wait:300,answer:allow,install:$work/layer-fader.zip,wait:300,answer:allow,install:$work/export-report.zip,wait:300,answer:allow,install:$work/star-kit.zip,wait:300,answer:without,wait:3500" --prefs plugins
  electron manager; pick manager e-manager manager; side manager
fi
if want export; then
  native export "install:$work/export-report.zip,wait:300,answer:allow,wait:500,export:export-report:report,wait:1500"
  electron export; pick export e-export export; side export
fi
if want shape; then
  live shape "install:$work/star-kit.zip,wait:400,answer:allow,wait:800,tool:star-kit:stamp,wait:500" 6 "xdotool mousemove 520 300; sleep 0.3; xdotool mousemove 522 302; sleep 0.3; xdotool click 1" FRAMELING_X=1
  electron shape; pick shape e-shape shape; side shape
fi
if want rings; then
  NODOC= live rings "wait:100" 5 "" FRAMELING_QUEST=bouncing-ball
  electron rings; pick rings e-rings rings; side rings
  NODOC= APPARGS="--show export:mp4" live rings2 "wait:100" 8 "" FRAMELING_QUEST=share-it
  electron rings2; pick rings2 e-rings2 rings2; side rings2
fi
if want showme; then
  NODOC= live showme "wait:100" 6 "" FRAMELING_QUEST=pixel-pal FRAMELING_QUEST_SHOWME=2
  electron showme; pick showme e-showme showme; side showme
fi
if want hello; then
  native hello "wait:100" --show onboarding
  native make "wait:100" --show onboarding:make
  native done "wait:100" --show onboarding:done
  electron hello; pick hello e-hello hello; pick hello e-make make; pick hello e-done done
  side hello; side make; side done
fi
echo "pictures in $out"
