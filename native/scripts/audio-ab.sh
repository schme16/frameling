#!/bin/bash
# Sound and lip sync in the Electron app and in the native one, side by side (Electron on the left): the timeline with sounds in it, the
# Lip sync panel, and a short H.264 clip with sound of the native app playing. Each app runs on a hidden X display of its own (never the
# desktop someone is using). The native app's sound goes to a WAV file (FRAMELING_AUDIO=file:...), which is laid on the recording where
# the playhead started moving (both are stamped with the wall clock), so the clip sounds as the app would on speakers. Needs
# `npm run build` in the repo, `cargo build --release -p fl-app` in native/, xdotool, ffmpeg, ImageMagick and Python.
#
#   native/scripts/audio-ab.sh <dark|light> <outDir>
set -u
theme=${1:-dark}; out=${2:-brand/ab/native-audio}
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/release/frameling}
W=1400; H=900; TLH=${TLH:-330}
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; [ -n "${KEEP:-}" ] || rm -rf "$work"; }
trap cleanup EXIT

free_display() { n=${1:-190}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
DA=$(free_display 210); Xvfb ":$DA" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
DB=$(free_display $((DA + 1))); Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & XB=$!; pids+=($XB); sleep 0.5

# The drawings, written by today's saver: the Lip sync template with a spoken line, and a bouncing ball with two sounds.
(cd "$root" && AUDIO_DEMO="$work/docs" npx vitest run test/native/audio.gen.test.ts >"$work/docs.log" 2>&1) || { cat "$work/docs.log"; exit 1; }

# ---- How the native app is started and driven (display B).
mkdir -p "$work/config"; printf '{"showWelcome":false}' > "$work/config/shell.json"
native() { # <drawing> <extra args...>
  local doc=$1; shift
  (cd "$root/native" && DISPLAY=:$DB FRAMELING_AUDIO=${AUDIO:-null} FRAMELING_AUDIO_LOG=${ALOG:-/dev/null} FRAMELING_LOG_TIMELINE=1 FRAMELING_LOG_COMMANDS=1 FRAMELING_CONFIG_DIR="$work/config" WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" "$doc" --size ${W}x${H} --theme "$theme" --timeline-h $TLH "$@" >"$work/native.log" 2>&1) & NPID=$!; pids+=($NPID)
  for i in $(seq 1 60); do grep -q "TIMELINE RECT" "$work/native.log" 2>/dev/null && break; sleep 0.5; done
  WIN=$(DISPLAY=:$DB xdotool search --name 'Frameling$' 2>/dev/null | head -1)
  echo "native window: ${WIN:-none}"
  sleep 2.5
}
nkey() { DISPLAY=:$DB xdotool windowfocus --sync "$WIN" 2>/dev/null; DISPLAY=:$DB xdotool key --clearmodifiers "$@"; }
stop_native() { kill $NPID 2>/dev/null; wait $NPID 2>/dev/null; }


if [ -z "${ONLY_CLIP:-}" ]; then
# ---- Electron, display A: it opens the two drawings in turn and says where its panels are.
cat > "$work/steps.json" <<JSON
[
 {"eval": "if (window.__shotTheme) __frameling.prefs.set({ theme: window.__shotTheme }); true"},
 {"eval": "__framelingIo.openPath('$work/docs/sound-demo.frameling')"},
 {"wait": 2500},
 {"eval": "(() => { __frameling.store().setUi({ frame: 14 }); const b = document.querySelector('.tl-root').getBoundingClientRect(); console.error('GEO1 ' + JSON.stringify({ tl: [b.left, b.top + 24, b.width, b.height] })); return true; })()"},
 {"wait": 5000},
 {"eval": "__framelingIo.openPath('$work/docs/lipsync-demo.frameling')"},
 {"wait": 2500},
 {"eval": "__frameling.store().setUi({ frame: 14 }); __frameling.run('view.panel.lipsync'); true"},
 {"wait": 1500},
 {"eval": "(() => { const p = document.querySelector('.ls-root'); const dock = p.closest('[class*=panel]') || p.parentElement; const b = dock.getBoundingClientRect(); console.error('GEO2 ' + JSON.stringify({ panel: [b.left, b.top + 24, b.width, b.height] })); return true; })()"},
 {"wait": 120000}
]
JSON
(cd "$root" && DISPLAY=:$DA SHOT_SHOW=1 SHOT_LOG=1 SHOT_W=$W SHOT_H=$H timeout 170 npx electron scripts/shoot.cjs "$work/electron" "ab:cosy:$theme:$work/steps.json" >"$work/electron.log" 2>&1) & pids+=($!)

# ---- Native, display B: the timeline picture first.
native "$work/docs/sound-demo.frameling" --frame 15
DISPLAY=:$DB xdotool mousemove 700 300; sleep 0.8
DISPLAY=:$DB import -window root "$work/b-timeline.png"
nrect=$(grep -o "TIMELINE RECT [^ ]* [^ ]* [^ ]* [^ ]*" "$work/native.log" | head -1)
stop_native

for i in $(seq 1 90); do grep -q "GEO1" "$work/electron.log" 2>/dev/null && break; sleep 1; done
sleep 0.8
DISPLAY=:$DA import -window root "$work/a-timeline.png"

# ---- the Lip sync panel: native.
native "$work/docs/lipsync-demo.frameling" --frame 15
DISPLAY=:$DB xdotool mousemove 1358 240 click 1; sleep 0.5; DISPLAY=:$DB xdotool mousemove 700 300; sleep 1.2
DISPLAY=:$DB import -window root "$work/b-panel.png"
stop_native
for i in $(seq 1 90); do grep -q "GEO2" "$work/electron.log" 2>/dev/null && break; sleep 1; done
sleep 0.8
DISPLAY=:$DA import -window root "$work/a-panel.png"

python3 - "$work" "$nrect" <<'PY'
import json, re, sys
work, nrect = sys.argv[1], sys.argv[2]
log = open(work + "/electron.log").read()
g1 = json.loads(re.search(r"GEO1 (\{.*\})", log).group(1))
g2 = json.loads(re.search(r"GEO2 (\{.*\})", log).group(1))
nl, nt, nw, nh = map(float, nrect.split()[2:6])
json.dump({"a_tl": g1["tl"], "a_panel": g2["panel"], "b_tl": [nl, nt, nw, nh]}, open(work + "/geo.json", "w"))
print(open(work + "/geo.json").read())
PY
read -r ATL <<<"$(python3 -c "import json;g=json.load(open('$work/geo.json'));print(*map(int,g['a_tl']))")"
set -- $ATL; ax=$1; ay=$2; aw=$3; ah=$4
read -r BTL <<<"$(python3 -c "import json;g=json.load(open('$work/geo.json'));print(*map(int,g['b_tl']))")"
set -- $BTL; bx=$1; by=$2; bw=$3; bh=$4
h=$(( ah > bh ? ah : bh )); wd=1010
convert "$work/a-timeline.png" -crop ${wd}x${h}+${ax}+${ay} +repage "$work/a-tl.png"
convert "$work/b-timeline.png" -crop ${wd}x${h}+${bx}+${by} +repage "$work/b-tl.png"
convert "$work/a-tl.png" "$work/b-tl.png" +append "$out/timeline-with-sound-$theme-side-by-side.png"
# The panel: each app's right-hand dock, from its top to the bottom of the window.
read -r APN <<<"$(python3 -c "import json;g=json.load(open('$work/geo.json'));print(*map(int,g['a_panel']))")"
set -- $APN; px=$1; py=$2; pw=$3
convert "$work/a-panel.png" -crop 330x640+$((px - 24))+$((py - 34)) +repage "$work/a-pn.png"
convert "$work/b-panel.png" -crop 400x640+1000+40 +repage "$work/b-pn.png"
convert "$work/a-pn.png" "$work/b-pn.png" +append "$out/lip-sync-panel-$theme-side-by-side.png"

fi

# ---- the clip: the native app playing the Lip sync drawing, with its sound. A fresh display for it, so nothing left over from the pictures
# (a focus, a pointer) can get in the way of the key that starts playing.
kill $XB 2>/dev/null; wait $XB 2>/dev/null; sleep 0.5
Xvfb ":$DB" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & XB=$!; pids+=($XB); sleep 0.8
export AUDIO="file:$work/native.wav" ALOG="$work/native.audio.log"
native "$work/docs/lipsync-demo.frameling" --frame 1
# Open the Lip sync panel and press Auto lip sync, so the mouth follows the voice when it plays.
DISPLAY=:$DB xdotool mousemove 1358 240 click 1; sleep 0.7
DISPLAY=:$DB xdotool mousemove 1265 111 click 1; sleep 2.5
DISPLAY=:$DB xdotool mousemove 1100 700; sleep 11
ffmpeg -y -loglevel info -use_wallclock_as_timestamps 1 -f x11grab -framerate 30 -video_size ${W}x${H} -i ":$DB+0,0" -c:v libx264 -preset veryfast -crf 20 -pix_fmt yuv420p "$work/raw.mp4" >"$work/rec.log" 2>&1 </dev/null & REC=$!; pids+=($REC)
sleep 1.2
nkey space
sleep 2.5
DISPLAY=:$DB import -window root "$work/b-playing.png"
sleep 3.1
nkey space
sleep 1.0
kill -INT $REC 2>/dev/null; wait $REC 2>/dev/null
stop_native
sleep 0.4
python3 - "$work" "$out/playback-with-sound-$theme.mp4" <<'PY'
import re, subprocess, sys
work, dest = sys.argv[1], sys.argv[2]
tv = float(re.search(r"start: ([0-9.]+)", open(work + "/rec.log").read()).group(1))
s = int(open(work + "/native.start.txt").read().strip()) / 1000.0
delta = s - tv
print("audio starts", round(delta, 3), "s after the picture does")
audio = ["-itsoffset", f"{delta:.3f}", "-i", work + "/native.wav"] if delta >= 0 else ["-ss", f"{-delta:.3f}", "-i", work + "/native.wav"]
cmd = ["ffmpeg", "-y", "-loglevel", "error", "-i", work + "/raw.mp4"] + audio + ["-c:v", "libx264", "-preset", "slow", "-crf", "22", "-pix_fmt", "yuv420p", "-vf", "crop=1400:900:0:0", "-c:a", "aac", "-b:a", "128k", "-ac", "2", "-shortest", "-movflags", "+faststart", dest]
subprocess.run(cmd, check=True)
PY
ls -l "$out"/*-$theme*
