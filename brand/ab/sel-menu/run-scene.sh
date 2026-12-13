#!/bin/bash
# run-scene.sh <scene> : shoots one scene in both themes, on a hidden display (capture.sh starts its own Xvfb).
# Needs DOCS (make-docs.py output), BIN, and OUT. Run on the media server, never on the desktop.
set -euo pipefail
scene=$1; shift
here=$(cd "$(dirname "$0")" && pwd)
for theme in dark light; do
  export FEED=$(mktemp)
  NAME=$scene-$theme FRAMELING_THEME=$theme SIZE=1280x800 \
    FRAMELING_CONFIG_DIR=$(mktemp -d) OUT=${OUT:-/tmp/selmenu-shots} BIN=${BIN} \
    ${ROOT}/native/scripts/capture.sh "$here/$scene.steps.sh" "$@" --cmd-file "$FEED"
done
