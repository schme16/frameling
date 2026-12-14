#!/bin/bash
# On the media server: livefinal.sh BIN OUTPREFIX [N]  draws one wandering line with the bristle brush (tools-bristle.json beside this script), takes
# a picture while the pen is still down (the live picture) and one after the lift (the finished line), of the same part of the window.
set -euo pipefail
if [ -z "${FRAMELING_IN_XVFB:-}" ]; then
    export FRAMELING_IN_XVFB=1
    exec xvfb-run -a -s "-screen 0 1600x1000x24" "$0" "$@"
fi
BIN=$1; OUT=$2; N=${3:-200}
HERE=$(cd "$(dirname "$0")" && pwd)
WORK=$(mktemp -d)
cleanup() { [ -n "${APID:-}" ] && kill "$APID" 2>/dev/null || true; rm -rf "$WORK"; }
trap cleanup EXIT
mkdir -p "$WORK/config"; printf '{"showWelcome":false,"onboarded":true,"firstDrawn":true}' > "$WORK/config/shell.json"; printf '{"declined":true}' > "$WORK/config/pen-check.json"
cp "${TOOLS_JSON:-$HERE/tools-bristle.json}" "$WORK/config/tools.json"
FRAMELING_PEN_TEST_DEVICE=XTEST FRAMELING_CONFIG_DIR="$WORK/config" FRAMELING_WINDOW=1400x900 "$BIN" --stats "${DOC:-$HERE/small.frameling}" > "$WORK/app.log" 2>&1 &
APID=$!
for _ in $(seq 1 120); do grep -q "^first frame" "$WORK/app.log" && break; sleep 0.5; done
sleep 1.5
WIN=$(xdotool search --name Frameling | head -1)
xdotool windowmove "$WIN" 0 0
python3 - "$WORK" "$N" <<'PY'
import math, sys
work, n = sys.argv[1], int(sys.argv[2])
f = lambda i: (int(290 + 2.2 * i + 30 * math.sin(i / 23.0)), int(330 + 70 * math.cos(i / 30.0) + 8 * math.cos(i / 4.0)))
pts = [f(i) for i in range(n)]
out, (px, py) = ["mousemove", str(pts[0][0]), str(pts[0][1]), "mousedown", "1"], pts[0]
for x, y in pts[1:]:
    out += ["mousemove_relative", "--", str(x - px), str(y - py), "sleep", "0.01"]
    px, py = x, y
open(work + "/down", "w").write(" ".join(out))
PY
sleep 0.5
xdotool $(cat "$WORK/down")
sleep 1.0
import -window root "$OUT-live.png"
xdotool mouseup 1
sleep 2.5
import -window root "$OUT-final.png"
echo "pictures: $OUT-live.png $OUT-final.png"
