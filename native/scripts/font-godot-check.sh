#!/bin/bash
# Opens a Frameling bitmap font in Godot, the way a game would: every letter checked against the .fnt list (where it is cut from, how far
# it moves on, the kerning pair), then words drawn with it on a hidden display and saved as a picture.
#
#   native/scripts/font-godot-check.sh [out.png]
# GODOT= picks the Godot binary (4.x). The font comes from fl-font's own test letters (FL_FONT_OUT).
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
GODOT=${GODOT:-/mnt/109313D2109313D2/godot-editors/editors/4.8-stable/Godot_v4.8-stable_linux.x86_64}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(cd "$root/native" && FL_FONT_OUT="$work" cargo test -q -p fl-font --test font the_bitmap_font >/dev/null)
mkdir -p "$work/proj"
printf '[application]\nconfig/name="Font check"\n' > "$work/proj/project.godot"
cp "$root/native/scripts/font-godot-check.gd" "$work/proj/check.gd"
shot=${1:-}
[ -n "$shot" ] && shot=$(realpath -m "$shot")
FONT_DIR="$work" SHOT="$shot" xvfb-run -a -s "-screen 0 800x600x24" "$GODOT" --path "$work/proj" --rendering-driver opengl3 --audio-driver Dummy -s check.gd 2>&1 | grep -E "PROBLEM|OK |pixels wide|ERROR" || true
test -z "$shot" || test -s "$shot"
