#!/bin/bash
# Is anything still waiting? Starts the built app on a hidden display, asks it which commands have no handler and which panels are
# only a stand-in, and fails if either list holds more than the panels named in ALLOWED_PANELS (the ones with a task of their own).
# The words side of "no 'not yet' text" is the test in crates/fl-app/tests/not_yet.rs.
#
#   native/scripts/command-coverage.sh            (after cargo build --release -p fl-app)
set -euo pipefail
cd "$(dirname "$0")/.."
BIN=${BIN:-${CARGO_TARGET_DIR:-target}/release/frameling}
ALLOWED_PANELS=${ALLOWED_PANELS:-"camera library"}
if [ -z "${FRAMELING_IN_XVFB:-}" ]; then
    export FRAMELING_IN_XVFB=1
    exec xvfb-run -a -s "-screen 0 1400x900x24" "$0" "$@"
fi
work=$(mktemp -d)
trap 'kill $APP 2>/dev/null || true; rm -rf "$work"' EXIT
export FRAMELING_CONFIG_DIR="$work/config" FRAMELING_COVERAGE_FILE="$work/coverage.txt"
mkdir -p "$FRAMELING_CONFIG_DIR"
WGPU_BACKEND=${WGPU_BACKEND:-vulkan} "$BIN" > "$work/app.log" 2>&1 &
APP=$!
for _ in $(seq 1 120); do grep -q '^done$' "$FRAMELING_COVERAGE_FILE" 2>/dev/null && break; sleep 0.5; done
grep -q '^done$' "$FRAMELING_COVERAGE_FILE" || { echo "The app never wrote its list; see $work/app.log" >&2; exit 2; }
bad=0
while IFS=$'\t' read -r kind id; do
    [ "$kind" = done ] && continue
    if [ "$kind" = panel ] && [[ " $ALLOWED_PANELS " == *" $id "* ]]; then echo "waiting on its own task: panel $id"; continue; fi
    echo "STILL WAITING: $kind $id"; bad=1
done < "$FRAMELING_COVERAGE_FILE"
[ $bad = 0 ] && echo "Every command has a handler and every panel is real (bar the ones named above)."
exit $bad
