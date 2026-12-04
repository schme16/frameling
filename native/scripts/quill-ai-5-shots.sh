#!/bin/bash
# Quill's room items, his new kinds of present, Doodle Together, the paper plane and a focus sprint, in the native app on hidden X
# displays of their own (never the desktop someone is using). Built on quill-ai-3-shots.sh (one app, one display, one scene). One scene and
# one theme a run:
#
#   room      the room with everything earned put out, and a close picture of each prop (sprout, plane, sketchbooks, easel, rug, mug, lamp,
#             fairy lights)
#   items     his whole window with the room items list open
#   presents  one picture of each kind of present (crayon, rainbow, stamp, sticker, postcard), his Presents tab, and a sheet of all five
#   doodle    Doodle Together as a clip (the card he draws on and your canvas, then the two-up card, then hanging both), and a picture of the card
#   plane     his paper plane: he launches it, goes after it and bats it back (a clip of the room)
#   focus     a focus sprint: the hourglass, then the stretch and a trick (a clip of the room), and a picture part-way through
#
#   BIN=<built frameling> native/scripts/quill-ai-5-shots.sh <dark|light> <outDir> <scene>
#
# Needs what quill-ai-3-shots.sh needs. Every run uses a throwaway FRAMELING_CONFIG_DIR.
set -u
theme=${1:-dark}; out=${2:-brand/ab/quill-ai-5}; scene=${3:-room}
root=$(cd "$(dirname "$0")/../.." && pwd)
case "$out" in /*) ;; *) out="$root/$out";; esac
mkdir -p "$out"; out=$(cd "$out" && pwd)
three="$root/native/scripts/quill-ai-3-shots.sh"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
export BIN=${BIN:-${CARGO_TARGET_DIR:-$root/native/target}/debug/frameling}

# The Quills as the file that holds him says: how well he knows you, and what he has earned.
python3 - "$tmp" <<'PY'
import json, sys, time
seen = ["trick:double-hop", "trick:bow", "trick:fetch", "trick:doodle", "trick:lap", "trick:play-dead", "gift.met", "gift.friends", "gift.good", "gift.best", "gift.always"]
props = ["eraserBall", "pottedSprout", "deskLamp", "paperPlane", "sketchbookStack", "cosyRug", "teaMug", "fairyLights", "miniEasel"]
def pet(name, closeness, days, earned, extra=None):
    d = {"metAt": 1, "closeness": closeness, "days": days, "lastDay": time.strftime("%Y-%m-%d"), "colours": ["#e5484d", "#3b82f6", "#22a559", "#f5a524", "#8b5cf6"], "things": [], "seen": seen, "presents": [], "lastPresentAt": 0}
    if earned:
        d["earnedProps"] = earned; d["placedProps"] = earned
        d["milestones"] = {"exported": "paperPlane" in earned, "evening": "deskLamp" in earned, "hadLamp": False}
    d.update(extra or {})
    json.dump(d, open(f"{sys.argv[1]}/{name}.json", "w"))
pet("full", 1000, 30, props)
pet("plane", 1000, 30, ["eraserBall", "paperPlane", "deskLamp"], {"closeness": 400})
pet("focus", 1000, 30, props)
def src():
    def stroke(i, col, pts, size):
        return {"id": f"s{i}", "type": "stroke", "points": [{"x": x, "y": y, "p": 0.6} for x, y in pts], "brush": {"size": size, "thinning": 0.2, "smoothing": 0.5, "streamline": 0.4, "taperStart": 0, "taperEnd": 0, "capStart": True, "capEnd": True}, "color": col, "opacity": 1}
    fill = {"id": "f1", "type": "fill", "paths": [{"points": [{"x": 130, "y": 250}, {"x": 130, "y": 160}, {"x": 250, "y": 160}, {"x": 250, "y": 250}], "closed": True}], "color": "#f0c27b", "opacity": 1}
    roof = {"id": "f2", "type": "fill", "paths": [{"points": [{"x": 110, "y": 165}, {"x": 190, "y": 100}, {"x": 270, "y": 165}], "closed": True}], "color": "#d0524f", "opacity": 1}
    door = {"id": "f3", "type": "fill", "paths": [{"points": [{"x": 175, "y": 250}, {"x": 175, "y": 200}, {"x": 205, "y": 200}, {"x": 205, "y": 250}], "closed": True}], "color": "#5b7ed8", "opacity": 1}
    sun = {"id": "p1", "type": "path", "paths": [{"points": [{"x": 320 + 28 * __import__("math").cos(a / 12 * 6.2832), "y": 70 + 28 * __import__("math").sin(a / 12 * 6.2832)} for a in range(12)], "closed": True}], "fill": "#f7d54a", "stroke": {"color": "#e0a020", "width": 4, "join": "round", "cap": "round"}, "opacity": 1}
    return {"width": 400, "height": 300, "background": "#fdf6e8", "shapes": [fill, roof, door, sun, stroke(1, "#2f7d4f", [(20, 262), (80, 250), (160, 262), (260, 252), (380, 262)], 9), stroke(2, "#3b82f6", [(40, 60), (70, 40), (110, 44), (140, 62)], 8)]}
json.dump(src(), open(f"{sys.argv[1]}/src.json", "w"))
pet("styles", 1000, 30, props, {"things": [{"id": "t1", "name": "Little house", "picture": "data:image/png;base64,iVBORw0KGgo=", "givenAt": 5, "source": src()}]})
PY

if [ "$scene" = room ]; then
  crop() { # name fullfile cx cy w h : a crop round a point in the screen's own pixels, blown up with hard edges
    convert "$2" -crop "${5}x${6}+$(( $3 - $5 / 2 ))+$(( $4 - $6 / 2 ))" +repage -filter point -resize 400% +repage "$out/$1-$theme.png"
  }
  # The room with him in it, doing something at the far end of the room...
  PET_FILE=$tmp/full.json NAME=props-room HOUR=${HOUR:-16} WEATHER=clear WAITFOR=${WAITFOR:-Snack} AFTER=${AFTER:-2} MAXWAIT=${MAXWAIT:-170} "$three" "$theme" "$out" pic "${SEED:-5}" | tail -1
  # ...and the same room bare (no him, no toys, nothing on the wall), so each prop can be seen on its own.
  FRAMELING_PET_BARE=1 PET_FILE=$tmp/full.json NAME=bare HOUR=${HOUR:-16} WEATHER=clear SECS=5 ROOMFILE=$tmp/bare.room FULLFILE=$tmp/bare.png "$three" "$theme" "$tmp" pic "${SEED:-5}" | tail -1
  read RL RB RW < "$tmp/bare.room"; RL=${RL%.*}; RB=${RB%.*}; RW=${RW%.*}
  at() { echo $(( 1030 + RL + 52 + (RW - 104) * $1 / 1000 )); }   # x in thousandths along the room
  fy=$(( 10 + RB - 16 )); top=$(( 10 + RB - 184 ))
  F=$tmp/bare.png
  crop prop-sprout "$F" "$(at 220)" $(( fy - 22 )) 70 56
  crop prop-plane "$F" "$(at 300)" $(( fy - 8 )) 50 30
  crop prop-sketchbooks "$F" "$(at 390)" $(( fy - 12 )) 70 40
  crop prop-easel "$F" "$(at 500)" $(( fy - 24 )) 70 64
  crop prop-rug "$F" "$(at 520)" $(( fy + 2 )) 150 36
  crop prop-mug "$F" $(( $(at 720) - 22 )) $(( fy - 32 )) 46 40
  # The lamp is lit at night, so that one is its own picture of the bare room after dark.
  FRAMELING_PET_BARE=1 PET_FILE=$tmp/full.json NAME=bare-night HOUR=21 WEATHER=clear SECS=5 FULLFILE=$tmp/bare-night.png "$three" "$theme" "$tmp" pic "${SEED:-5}" | tail -1
  crop prop-lamp "$tmp/bare-night.png" $(( $(at 720) + 14 )) $(( fy - 40 )) 70 60
  crop prop-lights "$F" $(( 1030 + RL + RW / 2 )) $(( top + 12 )) $(( RW - 8 )) 28
  say() { printf '%s\n' "$2" > "$out/$1-$theme.txt"; }
  say props-room "His room with everything he has earned put out: a sprout, the lamp, a paper plane, sketchbooks, a rug, a mug, fairy lights and a little easel."
  say prop-sprout "Potted sprout, earned after three days together. It grows leaves, and a flower after three weeks."
  say prop-plane "Paper plane, earned with your first export. He launches it and goes after it."
  say prop-sketchbooks "A stack of sketchbooks, earned with five saved drawings. He flicks through them."
  say prop-easel "His own little easel, earned when you are Inseparable. He admires it."
  say prop-rug "Cosy rug, earned at Friends."
  say prop-mug "Tea mug on his desk with steam, earned at Good friends. He warms his paws on it."
  say prop-lights "Fairy lights along the top of his room, earned at Best friends. They twinkle (and stand still with Reduce motion)."
  say prop-lamp "His desk lamp, lit at night. Earned by drawing in the evening (and kept by anyone who met him before props came in)."
  echo "done: room"
  exit 0
fi

if [ "$scene" = items ]; then
  PET_FILE=$tmp/full.json NAME=room-items RUN=quillPet.roomItems HOUR=16 WEATHER=clear SECS=7 "$three" "$theme" "$out" panel 5 | tail -1
  printf '%s\n' "His house with the room items list open: everything he has earned, what earned it, and a button to put each one out or away." > "$out/room-items-$theme.txt"
  exit 0
fi

# A caption for a picture or a clip: one line, in a .txt beside it.
say() { printf '%s\n' "$2" > "$out/$1-$theme.txt"; }
if [ "$theme" = dark ]; then bg='#1c1b26'; fg='#e9e6f5'; else bg='#f3efe6'; fg='#2a2540'; fi
font=/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf; [ -f "$font" ] || font=$(fc-match -f '%{file}' "sans:bold")

if [ "$scene" = presents ]; then
  # Each kind of present, made from the same little drawing by the app's own code, then his Presents tab with one of each on his shelf.
  pics=$tmp/pics
  (cd "$root/native" && FRAMELING_PRESENT_PICS=$pics FRAMELING_PRESENT_SRC=$tmp/src.json cargo test -p fl-app pictures_of_each_kind -- --ignored >"$tmp/cargo.log" 2>&1) || { tail -20 "$tmp/cargo.log" >&2; exit 1; }
  for k in crayon rainbow stamp sticker postcard; do
    convert -size 460x460 "xc:$bg" "$pics/$k.png" -gravity center -composite "$out/present-$k-$theme.png"
  done
  say present-crayon "The crayon present, which he can make from the start: your drawing redrawn with a wobbly hand."
  say present-rainbow "The rainbow present (Friends): every shape in one of the pencil colours he has been given."
  say present-stamp "The ink stamp present (Good friends): one ink, a tiny tilt and a light wobble, on cream paper."
  say present-sticker "The sticker present (Best friends): a thick white edge all round and a soft shadow under it."
  say present-postcard "The postcard present (Inseparable): a postcard border and a stamp the colour of the sky outside his window that day."
  montage -background "$bg" -fill "$fg" -font "$font" -pointsize 20 -tile 5x1 -geometry 360x360+8+8 \
    -label 'Crayon' "$pics/crayon.png" -label 'Rainbow' "$pics/rainbow.png" -label 'Ink stamp' "$pics/stamp.png" -label 'Sticker' "$pics/sticker.png" -label 'Postcard' "$pics/postcard.png" "$out/present-styles-$theme.png"
  say present-styles "All five kinds of present, left to right: crayon, rainbow, ink stamp, sticker and postcard, each from the same drawing."
  # His Presents tab, with one of each on the shelf.
  python3 - "$tmp" "$pics" <<'PY'
import base64, io, json, sys, time
from PIL import Image
tmp, pics = sys.argv[1], sys.argv[2]
d = json.load(open(f"{tmp}/styles.json"))
src = json.load(open(f"{tmp}/src.json"))
presents = []
for i, k in enumerate(["crayon", "rainbow", "stamp", "sticker", "postcard"]):
    im = Image.open(f"{pics}/{k}.png").convert("RGBA"); im.thumbnail((72, 72))
    b = io.BytesIO(); im.save(b, "PNG")
    p = {"id": f"g{i}", "kind": k, "name": "Little house", "picture": "data:image/png;base64," + base64.b64encode(b.getvalue()).decode(), "source": src, "seed": 7, "madeAt": time.time() * 1000 - i * 86400000, "opened": i < 2}
    if k in ("rainbow", "stamp"): p["colours"] = d["colours"][-4:]
    if k == "postcard": p["sky"] = "#78a8e6"
    presents.append(p)
d["presents"] = presents
json.dump(d, open(f"{tmp}/styles.json", "w"))
PY
  PET_FILE=$tmp/styles.json NAME=presents-tab RUN=quillPet.presents HOUR=16 WEATHER=clear SECS=7 "$three" "$theme" "$out" panel 5 | tail -1
  say presents-tab "His Presents tab with one of each kind on the shelf, newest first: postcard, sticker, stamp, rainbow, crayon."
  echo "done: presents"
  exit 0
fi

# Where the clips are cut from: the room alone (the default), or the canvas and his whole house together.
if [ "$scene" = doodle ]; then
  D=${D:-14}
  if [ -z "${ONLYCARD:-}" ]; then
    FRAMELING_PET_DOODLE_S=$D HANG_AT=$(( D + 6 )) PET_FILE=$tmp/full.json NAME=doodle HOUR=16 WEATHER=clear LEN=$(( D + 12 )) DRIVE=doodlefull \
      CLIPCROP="crop=1450:770:0:10" "$three" "$theme" "$out" clip "${SEED:-5}" | tail -1
    say doodle "Doodle Together: he is given two words and draws his own wobbly version on a card on his wall, line by line, while you sketch on your canvas. When the time is up the two-up card comes, and Hang both puts both on his wall."
  fi
  # And the two-up card, as a picture, for the help topic: the doodle is short enough that it ends while the sketch is still going.
  FRAMELING_PET_DOODLE_S=9 PET_FILE=$tmp/full.json NAME=doodle-card HOUR=16 WEATHER=clear SECS=4 DRIVE=doodle "$three" "$theme" "$out" panel 5 | tail -1
  say doodle-card "The card after a doodle together: his doodle beside a small picture of your canvas, with Hang both on his wall and Give him a scratch."
  echo "done: doodle"
  exit 0
fi

if [ "$scene" = plane ]; then
  PET_FILE=$tmp/plane.json NAME=plane HOUR=16 WEATHER=clear LEN=${LEN:-16} DRIVE=plane PLANE_AGAIN=8 "$three" "$theme" "$out" clip "${SEED:-5}" | tail -1
  say plane "Paper plane: he launches it across his room, runs after it and bats it back, then it folds away. It is his own game, so it never counts as a game of fetch."
  echo "done: plane"
  exit 0
fi

if [ "$scene" = focus ]; then
  S=${S:-10}
  FRAMELING_PET_FOCUS_S=$S PET_FILE=$tmp/focus.json NAME=focus HOUR=16 WEATHER=clear LEN=$(( S + 14 )) DRIVE=focus "$three" "$theme" "$out" clip "${SEED:-5}" | tail -1
  say focus "A focus sprint (made short here): he works at his desk beside a little hourglass while the sand runs down, then stretches, chirps and shows a trick."
  FRAMELING_PET_FOCUS_S=600 PET_FILE=$tmp/focus.json NAME=focus-panel HOUR=16 WEATHER=clear SECS=7 DRIVE=focus "$three" "$theme" "$out" panel 5 | tail -1
  say focus-panel "His house during a focus sprint: Stop focus and how long is left beside the buttons, and the hourglass on the floor by his desk."
  echo "done: focus"
  exit 0
fi
