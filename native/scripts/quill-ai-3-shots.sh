#!/bin/bash
# Quill's window, the weather outside it, his visitors and his soft sounds, in the native app on a hidden X display of its own (never the
# desktop someone is using). One scene and one theme a run:
#
#   pic      one picture of his room at an hour and in a weather:  HOUR=6.6 WEATHER=clear NAME=dawn  (KIND=bird has a visitor on the sill)
#   visitor  a bird lands on the sill and he goes to watch it (a clip, cut round the visit);  KIND=bird|butterfly|leaf. Seed 37 has him
#            strolling at the far side of his room when it lands, so the walk over is long enough to see. His wall and floor are left bare
#            (NOMADE=1) so he has no new toys to be busy with
#   clip     a few seconds of the window as it moves (rain falling, clouds drifting, stars twinkling):  HOUR=14 WEATHER=rain NAME=rain LEN=8
#   sounds   stroke him, toss him a colour, play fetch and wait for a visitor, with the sounds put back in (AAC audio in the mp4)
#   panel    the whole of his window (his words, his friendship bar and what he is like)
#   still    a picture with Reduce motion on (a check, not a clip): the sky stands still and nobody drops by
#
#   BIN=<built frameling> native/scripts/quill-ai-3-shots.sh <dark|light> <outDir> <pic|clip|visitor|sounds|still> [seed]
#
# Needs xdotool, ffmpeg, ImageMagick and Python with Pillow. Every run uses a throwaway FRAMELING_CONFIG_DIR. The app's own trace
# (FRAMELING_PET_TRACE=2) says where he, his ball and the visitors are. FRAMELING_PET_HOUR and FRAMELING_PET_WEATHER hold the sky still,
# FRAMELING_PET_VISITOR(_S) bring a visitor on cue, and FRAMELING_CUE_DIR makes his sounds land in a folder (named for the moment they
# played) instead of coming out of the speakers; RUN=<command id> is what the app runs at the start (default quillPet.open); the clip's audio is those, put back at the moment each one happened.
set -u
theme=${1:-dark}; out=${2:-brand/ab/quill-ai-3}; scene=${3:-pic}; seed=${4:-1}
root=$(cd "$(dirname "$0")/../.." && pwd)
case "$out" in /*) ;; *) out="$root/$out";; esac
mkdir -p "$out"; out=$(cd "$out" && pwd)
work=$(mktemp -d)
BIN=${BIN:-${CARGO_TARGET_DIR:-$root/native/target}/debug/frameling}
name=${NAME:-$scene}
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; [ -n "${KEEP:-}" ] && echo "kept $work" || rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-430}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 450); Xvfb ":$D" -screen 0 1600x1200x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.6
export DISPLAY=:$D
python3 "$root/native/help-media/make-docs.py" "$work/docs" >/dev/null
export FRAMELING_CONFIG_DIR=$work/cfg FRAMELING_AUDIO=null FRAMELING_PET_LOOK_MS=3600000 FRAMELING_AUTOMATION_DIR=$work/saved FRAMELING_PET_SEED=$seed FRAMELING_PET_TRACE=2
export FRAMELING_CUE_DIR=$work/cues
[ -n "${HOUR:-}" ] && export FRAMELING_PET_HOUR=$HOUR
[ -n "${WEATHER:-}" ] && export FRAMELING_PET_WEATHER=$WEATHER
case "$scene" in
  visitor) export FRAMELING_PET_VISITOR=${KIND:-bird} FRAMELING_PET_VISITOR_S=${EVERY:-22}; NOMADE=${NOMADE-1};;
  sounds)  export FRAMELING_PET_VISITOR=${KIND:-bird} FRAMELING_PET_VISITOR_S=${EVERY:-50};;
  pic)     [ -n "${KIND:-}" ] && export FRAMELING_PET_VISITOR=$KIND FRAMELING_PET_VISITOR_S=${EVERY:-4};;
esac
mkdir -p "$FRAMELING_CONFIG_DIR" "$work/saved" "$work/cues"
reduce=false; themearg=(--theme "$theme"); [ "$scene" = still ] && { reduce=true; themearg=(); }
printf '{"theme":"%s","showWelcome":false,"firstDrawn":true,"reduceMotion":%s,"sounds":true,"soundVolume":1.0}' "$theme" "$reduce" > "$FRAMELING_CONFIG_DIR/shell.json"
printf '{"workspace.follow":"never","nudge.drawn":"off","nudge.page":"off"}\n' > "$FRAMELING_CONFIG_DIR/choices.json"
printf '{"shown":99}' > "$FRAMELING_CONFIG_DIR/nudges.json"
printf '{"x":1030,"y":10,"w":420,"h":760}' > "$FRAMELING_CONFIG_DIR/quill-house.json"
printf '{"metAt":1,"closeness":40,"days":9,"lastDay":"%s","colours":["#e5484d","#3b82f6","#22a559"],"things":[],"seen":["trick:double-hop","trick:bow"],"presents":[],"lastPresentAt":0}' "$(date +%F)" > "$FRAMELING_CONFIG_DIR/quill-pet.json"
python3 - "$FRAMELING_CONFIG_DIR/quill-made.json" <<'PY'
import sys, json, io, base64, time
from PIL import Image, ImageDraw
def url(im):
    b = io.BytesIO(); im.save(b, "PNG"); return "data:image/png;base64," + base64.b64encode(b.getvalue()).decode()
def drawing(bg, strokes):
    im = Image.new("RGBA", (96, 72), bg); d = ImageDraw.Draw(im)
    for col, pts in strokes: d.line(pts, fill=col, width=4, joint="curve")
    return im
a = drawing("#fffaf0", [("#e5484d", [(8, 56), (30, 14), (52, 52), (70, 20), (88, 54)]), ("#3b82f6", [(8, 62), (88, 62)])])
b = drawing("#eef6ff", [("#22a559", [(10, 20), (48, 58), (86, 18)]), ("#f5a524", [(10, 54), (48, 14), (86, 56)])])
rows = [".XXXXX.", "XXXXXXX", "XO.X.OX", "XXXXXXX", "XX...XX", ".XXXXX.", ".X...X."]
s = Image.new("RGBA", (28, 28), (0, 0, 0, 0)); d = ImageDraw.Draw(s)
for y, r in enumerate(rows):
    for x, c in enumerate(r):
        if c in "XO": d.rectangle([x * 4, y * 4, x * 4 + 3, y * 4 + 3], fill="#f5a524" if c == "X" else "#2a2540")
now = time.time() * 1000
json.dump([{"id": "d-a", "name": "A zig-zag", "kind": "drawing", "picture": url(a), "madeAt": now - 1000},
           {"id": "d-b", "name": "Two crossings", "kind": "drawing", "picture": url(b), "madeAt": now - 2000},
           {"id": "s-a", "name": "A small creature", "kind": "sprite", "picture": url(s), "madeAt": now - 3000}], open(sys.argv[1], "w"))
PY

[ -n "${NOMADE:-}" ] && echo '[]' > "$FRAMELING_CONFIG_DIR/quill-made.json"
# PET_FILE=<json> starts him as that Quill (his personality, memories, colours), so two of them can be put side by side.
[ -n "${PET_FILE:-}" ] && cp "$PET_FILE" "$FRAMELING_CONFIG_DIR/quill-pet.json"
"$BIN" "$work/docs/blank-vector.frameling" ${themearg[@]} --size 1000x1000 --workspace draw --colours "${COLOUR:-#d64034}" --run "${RUN:-quillPet.open}" >"$work/app.log" 2>&1 & app=$!; pids+=($app)
for _ in $(seq 1 160); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; sleep 6
xdotool windowfocus --sync "$WIN" 2>/dev/null || true
xdotool mousemove 120 700; sleep 0.5

# Where his room is on the screen, from the app's own trace: left, bottom, width.
room_box() { grep -a 'quill-trace .* pos room=' "$work/app.log" | tail -1 | sed -E 's/.* pos room=([-0-9.]+),([-0-9.]+),([-0-9.]+) .*/\1 \2 \3/'; }

shot() {
  read RL RB RW < <(room_box)
  import -window root "$work/full.png"
  convert "$work/full.png" -crop "$(printf '%dx%d+%d+%d' "${RW%.*}" $((184 + ${EXTRA:-0})) $((1030 + ${RL%.*})) $((10 + ${RB%.*} - 184)))" +repage -filter point -resize 200% +repage "$out/$1-$theme.png"
}

if [ "$scene" = panel ]; then
  # The whole of his window, as it is after a few seconds (EXTRA is not used here). DRIVE=<scene> plays along first.
  if [ -n "${DRIVE:-}" ]; then python3 "$root/native/scripts/quill-ai-2-drive.py" "$work/app.log" 1030 10 "$DRIVE"; fi
  sleep "${SECS:-6}"
  import -window root "$work/full.png"
  convert "$work/full.png" -crop 420x760+1030+10 +repage "$out/$name-$theme.png"
  echo "done: $out/$name-$theme.png"
  exit 0
fi
if [ "$scene" = pic ] || [ "$scene" = still ]; then
  # DRIVE=treat|rub|fetch|... plays with him with the pointer first (quill-ai-2-drive.py), then the picture is taken.
  # With WAITFOR the pointer play carries on in the background while the log is watched for the line, so the picture is taken the moment he
  # says it and not after something else has been said.
  if [ -n "${DRIVE:-}" ]; then
    if [ -n "${WAITFOR:-}" ]; then python3 "$root/native/scripts/quill-ai-2-drive.py" "$work/app.log" 1030 10 "$DRIVE" & pids+=($!)
    else python3 "$root/native/scripts/quill-ai-2-drive.py" "$work/app.log" 1030 10 "$DRIVE"; fi
  fi
  sleep "${SECS:-6}"
  # WAITFOR=SunNap waits (up to MAXWAIT seconds) for what he sets off to do to be that, then AFTER more seconds, so the picture has him doing it.
  if [ -n "${WAITFOR:-}" ]; then
    for _ in $(seq 1 "${MAXWAIT:-150}"); do grep -aq "quill-trace [0-9.]* $WAITFOR" "$work/app.log" && break; sleep 1; done
    sleep "${AFTER:-5}"
  fi
  shot "$name"
  # ROOMFILE=<path> gets where his room was (left, bottom, width on the screen), FULLFILE=<path> the whole screen, for crops.
  [ -n "${ROOMFILE:-}" ] && echo "$RL $RB $RW" > "$ROOMFILE"
  [ -n "${FULLFILE:-}" ] && cp "$work/full.png" "$FULLFILE"
  # SAYFILE=<path> gets the last thing he said (the app's own trace), for a caption.
  [ -n "${SAYFILE:-}" ] && grep -a 'quill-trace [0-9.]* say ' "$work/app.log" | tail -1 | sed -E 's/^quill-trace [0-9.]+ say //' > "$SAYFILE"
  grep -a "quill-trace" "$work/app.log" | grep -av ' pos ' | sed -E 's/^quill-trace [0-9.]+ //' > "$work/what.txt"
  echo "done: $out/$name-$theme.png ($(grep -a -v '^ ' "$work/what.txt" | tail -1))"
  exit 0
fi

ffmpeg -y -loglevel error -f x11grab -framerate 24 -video_size 1600x1100 -i ":$D+0,0" -c:v libx264 -preset veryfast -crf 18 -pix_fmt yuv420p "$work/raw.mp4" >/dev/null 2>&1 </dev/null & rec=$!
for _ in $(seq 1 60); do [ -s "$work/raw.mp4" ] && break; sleep 0.05; done
recstart=$(date +%s.%N); t0=$(date +%s)
case "$scene" in
  visitor) sleep "${SECS:-48}";;
  clip)
    # DRIVE=<scene> plays along with the pointer or the keys while it records (quill-ai-2-drive.py), for the things that need a hand.
    if [ -n "${DRIVE:-}" ]; then python3 "$root/native/scripts/quill-ai-2-drive.py" "$work/app.log" 1030 10 "$DRIVE" & pids+=($!); fi
    sleep "$(( ${LEN:-8} + 3 ))";;
  sounds)
    python3 "$root/native/scripts/quill-ai-2-drive.py" "$work/app.log" 1030 10 sounds
    # Then a still stretch for a visitor, so the chirp is in it.
    # He may be busy with a ball when it lands; wait until he has actually gone to look (his chirp), then a few seconds more.
    for _ in $(seq 1 90); do grep -aq 'quill-trace [0-9.]* WatchVisitor' "$work/app.log" && break; sleep 1; done
    sleep 5
    ;;
esac
kill -INT $rec 2>/dev/null; wait $rec 2>/dev/null
[ -n "${KEEP:-}" ] && cp "$work/raw.mp4" "$work/keep-raw.mp4"
read RL RB RW < <(room_box)
RW=${RW%.*}; RL=${RL%.*}; RB=${RB%.*}
grep -a "quill-trace" "$work/app.log" | grep -av ' pos ' | awk -v s="$recstart" '{t=$2 - s; $1=""; $2=""; printf "%6.1fs%s\n", t, $0}' > "$out/$name-$theme.trace" || true
crop="crop=$((RW - RW % 2)):184:$((1030 + RL)):$((10 + RB - 184)),scale=$(( (RW - RW % 2) * 2 )):368:flags=neighbor"
[ "$scene" = sounds ] && crop="crop=420:560:1030:10"
# CLIPCROP="crop=W:H:X:Y,scale=..." films some other part of the screen (the canvas beside his house, say).
[ -n "${CLIPCROP:-}" ] && crop="$CLIPCROP"
if [ "$scene" = clip ]; then
  ffmpeg -y -loglevel error -ss 1.5 -i "$work/raw.mp4" -t "${LEN:-8}" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "$crop" -movflags +faststart -an "$out/$name-$theme.mp4"
elif [ "$scene" = visitor ]; then
  # Cut round the visit: from just before it arrives to just after it has gone.
  read SS LEN < <(python3 - "$work/app.log" "$recstart" <<'PY'
import re, sys
log, start = sys.argv[1], float(sys.argv[2])
arr = left = None
for line in open(log, errors="replace"):
    m = re.search(r"quill-trace ([\d.]+) visitor \w+ (arrived|left|startled)", line)
    if m:
        t = float(m.group(1)) - start
        if m.group(2) == "arrived" and arr is None: arr = t
        elif m.group(2) in ("left", "startled") and arr is not None and left is None: left = t
arr = arr if arr is not None else 6.0
left = left if left is not None else arr + 16.0
print("%.1f %.1f" % (max(arr - 1.5, 0), min(left - arr + 3.0, 24.0)))
PY
)
  ffmpeg -y -loglevel error -ss "$SS" -i "$work/raw.mp4" -t "$LEN" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -vf "$crop" -movflags +faststart -an "$out/$name-$theme.mp4"
else
  # The sounds: each one the app played, at the moment it did, mixed into one track. The clip is cut to a few seconds round the first
  # of each kind (and the whole of each rally), so it stays short, and each cue's place in the cut clip is written beside it.
  python3 - "$work/cues" "$recstart" "$work/cues.wav" "$work/segs.txt" "$out/$name-$theme.cues" <<'PY'
import array, glob, os, sys, wave
d, start, out, segs, cuesfile = sys.argv[1], float(sys.argv[2]), sys.argv[3], sys.argv[4], sys.argv[5]
rate = 48000
tracks = []
for f in sorted(glob.glob(os.path.join(d, "*.wav"))):
    base = os.path.basename(f)[:-4]
    at, _, cue = base.partition("-")
    w = wave.open(f); n = w.getnframes(); s = array.array("h"); s.frombytes(w.readframes(n)); w.close()
    tracks.append((int(at) / 1000.0 - start, cue, s))
end = max([t + len(s) / rate for t, _, s in tracks] + [1.0]) + 1.0
mix = [0.0] * int((max(end, 1) + 1) * rate)
for t, cue, s in tracks:
    i0 = int(max(t, 0) * rate)
    for i, v in enumerate(s):
        if i0 + i < len(mix): mix[i0 + i] += v / 32768.0
peak = max([abs(v) for v in mix] + [1e-9])
# The app's sounds are quiet on purpose; bring the clip up so they can be heard, and no more than that.
g = min(0.7 / peak, 8.0)
o = wave.open(out, "wb"); o.setnchannels(1); o.setsampwidth(2); o.setframerate(rate)
o.writeframes(array.array("h", [max(-32767, min(32767, int(v * g * 32767))) for v in mix]).tobytes()); o.close()
# Where to cut: round the first of each kind, wider for the chirp (so the visitor arriving and him walking over are in it) and the rally.
first = {}
for t, cue, _ in tracks:
    first.setdefault(cue, t)
wins = []
for cue, t in sorted(first.items(), key=lambda x: x[1]):
    before, after = {"petChirp": (4.0, 2.5), "petRally": (2.5, 3.2), "petPurr": (1.2, 3.0)}.get(cue, (1.0, 2.0))
    wins.append([max(t - before, 0.0), t + after])
# Every note of a rally, so it can be heard to climb.
for t, cue, _ in tracks:
    if cue == "petRally": wins.append([max(t - 1.2, 0.0), t + 1.8])
wins.sort()
merged = []
for w in wins:
    if merged and w[0] <= merged[-1][1] + 0.4: merged[-1][1] = max(merged[-1][1], w[1])
    else: merged.append(w)
open(segs, "w").write(" ".join("%.2f,%.2f" % (a, b) for a, b in merged))
# Each cue in the cut clip's own time.
lines, off = [], 0.0
for a, b in merged:
    for t, cue, _ in tracks:
        if a <= t < b: lines.append("%5.1fs %s" % (off + t - a, cue))
    off += b - a
open(cuesfile, "w").write("\n".join(lines) + "\n")
print("cut", merged, "gain x%.1f" % g, file=sys.stderr)
PY
  filt=""; n=0; ins=""
  for seg in $(cat "$work/segs.txt"); do a=${seg%,*}; b=${seg#*,}
    filt="$filt[0:v]trim=start=$a:end=$b,setpts=PTS-STARTPTS,$crop[v$n];[1:a]atrim=start=$a:end=$b,asetpts=PTS-STARTPTS[a$n];"
    ins="$ins[v$n][a$n]"; n=$((n + 1))
  done
  ffmpeg -y -loglevel error -i "$work/raw.mp4" -i "$work/cues.wav" -filter_complex "${filt}${ins}concat=n=$n:v=1:a=1[v][a]" -map "[v]" -map "[a]" -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -c:a aac -b:a 128k -movflags +faststart "$out/$name-$theme.mp4"
fi
echo "done: $out/$name-$theme.mp4 ($(( $(date +%s) - t0 )) s)"
