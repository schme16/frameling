#!/bin/bash
# Before and after pictures of the panels that were squeezed at a narrow width (Particles, Effects, Lip sync), side by side (before on
# the left), in both themes, on hidden X displays, never the desktop someone is using:
#   particles-<theme>-narrow.png   the Particles panel in Properties at the narrowest width
#   particles-<theme>-tabs.png     the same panel with the tabs layout, crisp look
#   effects-<theme>-narrow.png     the Effects panel (tabs layout) with a stack of effects, narrowest
#   lipsync-<theme>-narrow.png     the Lip sync panel (tabs layout) with a mouth, narrowest
# BEFORE=<a build from before the change> and BIN=<the build after> (default target/debug/frameling).
#
#   native/scripts/fx2-ab.sh <outDir>
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
out=${1:-brand/ab/native-fx-2}
mkdir -p "$root/$out"; out=$(cd "$root/$out" && pwd)
BIN=${BIN:-$root/native/target/debug/frameling}
BEFORE=${BEFORE:?BEFORE=<the build from before>}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
docs="$root/native/goldens/render/docs"
# A drawing with a mouth (the Lip sync template and a spoken line), written by today's saver.
(cd "$root" && AUDIO_DEMO="$work/docs" npx vitest run test/native/audio.gen.test.ts >"$work/docs.log" 2>&1) || { cat "$work/docs.log"; exit 1; }

shot() { # bin theme look side demo size doc commandOrEmpty name
    local bin=$1 theme=$2 look=$3 side=$4 demo=$5 size=$6 doc=$7 cmd=$8 name=$9
    local conf; conf=$(mktemp -d); printf '{"particles.where":"new-layer"}' > "$conf/choices.json"
    if [ -n "$cmd" ]; then printf 'key ctrl+k\ntype "%s"\nkey Return\npause 2\nshot %s\n' "$cmd" "$name" > "$work/steps-$name.sh"; else printf 'pause 2\nshot %s\n' "$name" > "$work/steps-$name.sh"; fi
    (cd "$root/native" && SIZE=$size OUT="$work/shots" FRAMELING_CONFIG_DIR="$conf" FRAMELING_THEME=$theme FRAMELING_LOOK=$look SHELL_EXTRA="\"rightSide\":\"$side\"" FRAMELING_DOCK_DEMO=$demo BIN=$bin scripts/capture.sh "$work/steps-$name.sh" "$doc" --frame 14 >/dev/null 2>&1)
    rm -rf "$conf"
}
pair() { # name theme look side demo size doc cmd cropW cropX cropH
    local name=$1 theme=$2 look=$3 side=$4 demo=$5 size=$6 doc=$7 cmd=$8 cw=$9 cx=${10} ch=${11}
    shot "$BEFORE" "$theme" "$look" "$side" "$demo" "$size" "$doc" "$cmd" b
    shot "$BIN" "$theme" "$look" "$side" "$demo" "$size" "$doc" "$cmd" a
    convert "$work/shots/b.png" -crop "${cw}x${ch}+${cx}+0" +repage -gravity north -background none "$work/b.png"
    convert "$work/shots/a.png" -crop "${cw}x${ch}+${cx}+0" +repage "$work/a.png"
    convert "$work/b.png" -background '#888' -splice 6x0 "$work/a.png" +append -bordercolor '#888' "$out/$name.png"
}
for theme in dark light; do
    pair "particles-$theme-narrow" $theme cosy inspector right-200 1400x1700 "$docs/particles-showcase.frameling" "Add particles: Smoke" 330 1070 1700
    pair "particles-$theme-tabs" $theme crisp tabs right-200 1400x1100 "$docs/particles-showcase.frameling" "Add particles: Smoke" 330 1070 1100
    pair "effects-$theme-narrow" $theme cosy tabs front-effects+right-200 1400x1700 "$docs/fx-stack.frameling" "" 330 1070 1700
    pair "lipsync-$theme-narrow" $theme cosy tabs front-lipsync+right-200 1400x1000 "$work/docs/lipsync-demo.frameling" "" 330 1070 1000
done
ls -l "$out"
