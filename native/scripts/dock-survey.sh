#!/bin/bash
# Every panel docked in a side dock and along the bottom, small and large, cropped to the dock. For the responsive-docks survey.
#
#   BIN=path/to/frameling OUT=folder THEME=dark|light native/scripts/dock-survey.sh [panel ...]
#
# Writes OUT/<panel>-<where>-<size>.png (where: side or bottom; size: small or large). With no panels given, every one in panels.json.
set -uo pipefail
cd "$(dirname "$0")/.."
OUT=${OUT:-target/survey}; mkdir -p "$OUT"
THEME=${THEME:-dark}
FILE=${FILE:-fixtures/pan-fill-gap.frameling}
# DOCS=folder with tiles.frameling, rig.frameling, artboards.frameling, slices.frameling (native/scripts/*-doc.py; rig-busy-doc.py for the rig)
# gives those panels something to show.
DOCS=${DOCS:-}
PANELS=("$@")
file_for() {
    local f=$FILE
    case $1 in
        tileset) [ -f "$DOCS/tiles.frameling" ] && f=$DOCS/tiles.frameling ;;
        slices) [ -f "$DOCS/slices.frameling" ] && f=$DOCS/slices.frameling ;;
        rig) [ -f "$DOCS/rig.frameling" ] && f=$DOCS/rig.frameling ;;
        artboards|clip-drawings|clip-play|clip-flow) [ -f "$DOCS/artboards.frameling" ] && f=$DOCS/artboards.frameling ;;
    esac
    echo "$f"
}
[ ${#PANELS[@]} = 0 ] && mapfile -t PANELS < <(python3 -c "import json;print('\n'.join(p['id'] for p in json.load(open('data/registry/panels.json'))))")
# name:demo-extra:crop
SIDE_SMALL=${SIDE_SMALL:-230}; SIDE_LARGE=${SIDE_LARGE:-460}; BOT_SMALL=${BOT_SMALL:-200}; BOT_LARGE=${BOT_LARGE:-300}
shoot() { # panel where size demo crop
    local p=$1 w=$2 s=$3 demo=$4 crop=$5 tmp
    tmp=$(mktemp -d)
    [ -n "${SELECT:-}" ] && demo="$demo+select"
    PREFS_JSON="${PREFS_JSON:-{\}}" THEME=$THEME OUT=$tmp timeout 120 scripts/dock-shots.sh "$demo" "$(file_for $p)" >/dev/null 2>&1
    if [ -f "$tmp/$demo.png" ]; then convert "$tmp/$demo.png" -crop "$crop" +repage "$OUT/$p-$w-$s.png"; else echo "no picture: $p $w $s"; fi
    rm -rf "$tmp"
}
for p in "${PANELS[@]}"; do
    # Side docks in Rail mode, so the panel is on show by itself (the default Properties style folds some of them into one list).
    export PREFS_JSON='{"rightSide":"rail"}'
    show=show; case $p in timeline|scripts) show=side;; esac
    shoot $p side small "$show-$p+right-$SIDE_SMALL" "$((SIDE_SMALL + 110))x900+$((1400 - SIDE_SMALL - 110))+0"
    shoot $p side large "$show-$p+right-$SIDE_LARGE" "$((SIDE_LARGE + 110))x900+$((1400 - SIDE_LARGE - 110))+0"
    export PREFS_JSON='{}'
    shoot $p bottom small "bottom-$p+bottomh-$BOT_SMALL" "1400x$((BOT_SMALL + 80))+0+$((900 - BOT_SMALL - 80))"
    shoot $p bottom large "bottom-$p+bottomh-$BOT_LARGE" "1400x$((BOT_LARGE + 80))+0+$((900 - BOT_LARGE - 80))"
done
# SELECT=1 picks every shape first, for the panels that have nothing to say until something is picked.
# Properties (the right side's default style: sections for what you are doing in one list), narrow, medium and dragged wide.
if [ -n "${PROPS:-}" ]; then
    export PREFS_JSON='{}'
    shoot properties side small "right-$SIDE_SMALL" "$((SIDE_SMALL + 110))x900+$((1400 - SIDE_SMALL - 110))+0"
    shoot properties side large "right-$SIDE_LARGE" "$((SIDE_LARGE + 110))x900+$((1400 - SIDE_LARGE - 110))+0"
    shoot properties wide large "right-${WIDE:-820}" "$((${WIDE:-820} + 110))x900+$((1400 - ${WIDE:-820} - 110))+0"
fi
