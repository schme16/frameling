#!/bin/bash
# The first start after a crash, on a hidden X display: a leftover run marker is written into a throwaway settings folder, so the
# app finds it the way it would after a real crash, and the picture is taken once the note has had its moment.
# BIN= picks the build (the installed one for a "before"). Needs a build made with FRAMELING_INGEST_KEY for Quill's offer to send.
#
#   native/scripts/crash-quill-shot.sh <dark|light> <out.png> [extra shell.json settings, e.g. '"showQuill":false']
# WAIT=seconds before the picture (default 6). W, H = the window (default 1400x900). ACT="mousemove X Y click 1" then presses something.
set -u
theme=${1:-dark}; out=${2:-crash-quill-$theme.png}; extra=${3:-}
W=${W:-1400}; H=${H:-900}
root=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
BIN=${BIN:-$root/native/target/debug/frameling}
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null; done; sleep 0.3; rm -rf "$work"; }
trap cleanup EXIT
free_display() { n=${1:-300}; while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done; echo "$n"; }
D=$(free_display 300); Xvfb ":$D" -screen 0 ${W}x${H}x24 -nolisten tcp >/dev/null 2>&1 & pids+=($!); sleep 0.5
export DISPLAY=:$D
mkdir -p "$work/cfg"
export FRAMELING_CONFIG_DIR=$work/cfg
printf '{"theme":"%s","look":"cosy","onboarded":true,"firstDrawn":true%s}\n' "$theme" "${extra:+,$extra}" > "$FRAMELING_CONFIG_DIR/shell.json"
now=$(($(date +%s) * 1000))
printf '{"v":1,"state":"running","pid":4000000,"startedAt":%d,"version":"0.2.0","platform":"linux x86_64","events":[],"alive":{"at":%d,"peakMB":1400,"lowestFreeMB":2100}}\n' $((now - 600000)) $((now - 30000)) > "$FRAMELING_CONFIG_DIR/running.json"
FRAMELING_WINDOW=${W}x${H} FRAMELING_AUDIO=null WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" >"$work/app.log" 2>&1 & pids+=($!)
for _ in $(seq 1 120); do WIN=$(xdotool search --name 'Frameling$' 2>/dev/null | head -1 || true); [ -n "${WIN:-}" ] && break; sleep 0.25; done
[ -n "${WIN:-}" ] || { echo "no window; see $work/app.log" >&2; tail -5 "$work/app.log" >&2; exit 1; }
xdotool windowmove "$WIN" 0 0; xdotool windowsize "$WIN" $W $H
sleep "${WAIT:-6}"
import -window root "$out"
# ACT="mousemove X Y click 1" is an xdotool line run after the first picture; a second picture and the answers kept follow it.
if [ -n "${ACT:-}" ]; then
  xdotool $ACT; sleep "${ACT_WAIT:-2}"
  import -window root "${out%.png}-after.png"
  echo "wrote ${out%.png}-after.png"
  for f in choices.json shell.json; do echo "== $f"; cat "$FRAMELING_CONFIG_DIR/$f" 2>/dev/null; echo; done
fi
[ -n "${KEEPLOG:-}" ] && cp "$work/app.log" "$KEEPLOG"
echo "wrote $out"
