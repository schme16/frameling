#!/bin/bash
# Quill's personality and what he says about his day, in the native app on hidden X displays of their own (never the desktop someone is
# using). Built on quill-ai-3-shots.sh, which does the real work (one app, one display, one scene). One scene and one theme a run:
#
#   pair    two Quills with different personalities, side by side over the same stretch of time (same dice, same room, same hour): a cosy
#           sketcher on the left and a bouncy pixel buddy on the right, as one H.264 clip with their tags written over them
#   lines   a picture of each of a few lines he says because of where he is and what he has noticed, each with the situation that caused it
#           (rain at the window, a night sky, a bird in the snow, a colour he loves, an Undo run, something about himself, a moment he
#           remembers)
#   panel   the whole of his window for each of the two, showing the few warm words about who he is under his friendship bar
#
#   BIN=<built frameling> native/scripts/quill-ai-4-shots.sh <dark|light> <outDir> <pair|lines|panel>
#
# Needs what quill-ai-3-shots.sh needs (xdotool, ffmpeg, ImageMagick, Python with Pillow). Every run uses a throwaway FRAMELING_CONFIG_DIR.
set -u
theme=${1:-dark}; out=${2:-brand/ab/quill-ai-4}; scene=${3:-pair}
root=$(cd "$(dirname "$0")/../.." && pwd)
case "$out" in /*) ;; *) out="$root/$out";; esac
mkdir -p "$out"; out=$(cd "$out" && pwd)
three="$root/native/scripts/quill-ai-3-shots.sh"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
export BIN=${BIN:-${CARGO_TARGET_DIR:-$root/native/target}/debug/frameling}

# The Quills, as the file that holds him says: how he has grown (three leanings, what colours he has had) and the moments he remembers.
python3 - "$tmp" <<'PY'
import json, sys, time
day, now = 86400000, time.time() * 1000
seen = ["trick:double-hop", "trick:bow", "trick:fetch", "trick:doodle", "trick:lap", "trick:play-dead", "gift.met", "gift.friends", "gift.good"]
blue = [0] * 12; blue[7] = 9; blue[0] = 2; blue[4] = 1
def pet(name, e, c, s, hue, mem=None):
    d = {"metAt": 1, "closeness": 140, "days": 12, "lastDay": time.strftime("%Y-%m-%d"), "colours": ["#e5484d", "#3b82f6", "#22a559"], "things": [], "seen": seen, "presents": [], "lastPresentAt": 0,
         "personality": {"energyStyle": e, "craftStyle": c, "socialStyle": s, "hueCounts": hue}}
    if mem: d["memories"] = mem
    json.dump(d, open(f"{sys.argv[1]}/{name}.json", "w"))
pet("cosy", -0.8, -0.5, 0.0, blue)
pet("zippy", 0.8, 0.6, 0.0, blue)
pet("plain", 0.0, 0.0, 0.0, [0] * 12)
pet("memory", 0.0, -0.5, 0.0, blue, [{"kind": "firstDrawing", "label": "", "dateMs": now - 9 * day}, {"kind": "bestRally", "label": "7", "dateMs": now - 3 * day}])
PY

if [ "$scene" = panel ]; then
  for who in cosy zippy; do
    PET_FILE=$tmp/$who.json NAME=panel-$who "$three" "$theme" "$out" panel 5 | tail -1
  done
  exit 0
fi

if [ "$scene" = pair ]; then
  seed=${SEED:-5}; len=${LEN:-24}
  # Both start together, on displays of their own, and both are given the same dice.
  PET_FILE=$tmp/cosy.json NAME=cosy HOUR=15 WEATHER=clear LEN=$len "$three" "$theme" "$tmp" clip "$seed" >"$tmp/a.log" 2>&1 & a=$!
  sleep 4
  PET_FILE=$tmp/zippy.json NAME=zippy HOUR=15 WEATHER=clear LEN=$len "$three" "$theme" "$tmp" clip "$seed" >"$tmp/b.log" 2>&1 & b=$!
  wait $a $b
  [ -s "$tmp/cosy-$theme.mp4" ] && [ -s "$tmp/zippy-$theme.mp4" ] || { cat "$tmp/a.log" "$tmp/b.log" >&2; exit 1; }
  cp "$tmp/cosy-$theme.trace" "$out/personalities-cosy-$theme.trace"; cp "$tmp/zippy-$theme.trace" "$out/personalities-zippy-$theme.trace"
  if [ "$theme" = dark ]; then bg=0x1c1b26; fg=white; else bg=0xf3efe6; fg=0x2a2540; fi
  font=/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf; [ -f "$font" ] || font=$(fc-match -f '%{file}' "sans:bold")
  ffmpeg -y -loglevel error -i "$tmp/cosy-$theme.mp4" -i "$tmp/zippy-$theme.mp4" -filter_complex \
    "[0:v]pad=iw+8:ih+48:0:48:color=$bg[a];[1:v]pad=iw+8:ih+48:8:48:color=$bg[b];[a][b]hstack=inputs=2,drawtext=fontfile=$font:text='Cosy sketcher':fontcolor=$fg:fontsize=26:x=(w/4-text_w/2):y=10,drawtext=fontfile=$font:text='Bouncy pixel buddy':fontcolor=$fg:fontsize=26:x=(3*w/4-text_w/2):y=10,pad=ceil(iw/2)*2:ceil(ih/2)*2:color=$bg" \
    -c:v libx264 -preset slow -crf 22 -pix_fmt yuv420p -movflags +faststart -an "$out/personalities-$theme.mp4"
  echo "done: $out/personalities-$theme.mp4"
  exit 0
fi

# One line he says, in the situation that makes him say it. Each is a picture of his room and the words under it, and a caption that says
# what happened and what he said.
line() { # name, situation, pet, waitfor, extra env...
  local name=$1 situation=$2 who=$3 wait=$4; shift 4
  # ONLY="line-rain line-night" runs just those.
  [ -z "${ONLY:-}" ] || [[ " $ONLY " == *" $name "* ]] || return 0
  env EXTRA=84 "$@" PET_FILE=$tmp/$who.json NAME=$name AFTER=${AFTER:-1} MAXWAIT=${MAXWAIT:-170} WAITFOR="$wait" SAYFILE=$tmp/$name.said "$three" "$theme" "$out" pic "${SEED:-5}" | tail -1
  printf '%s. He says: "%s"\n' "$situation" "$(cat "$tmp/$name.said" 2>/dev/null)" > "$out/$name-$theme.txt"
}
line line-rain "It is raining outside his window and he has stopped to look out at it" plain 'say Rain on the glass\|say Pitter patter\|say Listen, it is raining' HOUR=14 WEATHER=rain
line line-night "It is night outside his window and he looks out at the stars" plain 'say The stars are out\|say It.s properly dark\|say Look at all those stars' HOUR=22.5 WEATHER=clear
line line-bird-snow "A bird has landed on his sill while it is snowing" plain 'WatchVisitor' HOUR=14 WEATHER=snow KIND=bird EVERY=6 AFTER=2
line line-fav-colour "He loves sky blue, and you toss him a sky blue colour to catch" cosy 'say Ooh, my absolute favourite\|say That.s the one\|say A sky blue one' DRIVE=treat COLOUR='#60a5fa' HOUR=14 WEATHER=clear SECS=1 MAXWAIT=90
line line-undo "You pressed Undo five times in a row and he came over to keep you company" plain 'say I.m right here\|say Every drawing\|say Undo.s a good friend' DRIVE=undo HOUR=14 WEATHER=clear SECS=1 MAXWAIT=90
line line-cosy "He has grown into a cosy sketcher, and in a calm moment says something about himself" cosy 'say I could stay right here\|say Everything.s better slow\|say Is it nap' HOUR=15 WEATHER=clear
line line-zippy "He has grown into a bouncy pixel buddy, and in a calm moment says something about himself" zippy 'say Right! What.s next\|say Ooh, can we do something\|say I.ve been hopping' HOUR=15 WEATHER=clear
line line-memory "He remembers your first saved drawing and your best game of fetch, and brings one up by its date" memory 'say Remember\|say I was thinking about\|say Funny, I was just' HOUR=15 WEATHER=clear EXTRA=106
