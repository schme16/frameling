#!/bin/bash
# The Join window (or Send, Receive, the review card) of one build on a hidden X display of its own, as a picture. Used for before | after
# pictures of the sharing windows' button rows. The first time a review starts it asks whose servers carry a code; this takes the public ones.
#
#   native/scripts/sharing-windows.sh <bin> <dark|light> <command id> <out.png>     e.g. review.join, file.receiveCode, file.shareCode
set -u
bin=$1; theme=$2; cmd=$3; out=$4
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d); pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; rm -rf "$work"; }
trap cleanup EXIT
n=240; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done
Xvfb ":$n" -screen 0 1200x800x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.6
mkdir -p "$work/cfg"; printf '{"showWelcome":false}' > "$work/cfg/shell.json"
(cd "$root/native" && DISPLAY=:$n FRAMELING_CONFIG_DIR="$work/cfg" timeout 60 "$bin" goldens/file/template-bouncing-ball.frameling --size 1200x800 --theme "$theme" --run "$cmd" >"$work/log" 2>&1) & pids+=($!)
sleep 7
DISPLAY=:$n xdotool mousemove 766 638 click 1; sleep 2.5
DISPLAY=:$n import -window root "$out"
