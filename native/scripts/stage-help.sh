#!/bin/bash
# Copies the help pictures and clips (public/help, 856 files, about 47 MB) to a `help` folder, for a package to put beside the program.
# The native app reads them from the disk when a topic is opened (`app/help/media.rs`), so they stay out of the binary, as today's
# stay out of the JavaScript: `help/` inside the app's own files.
#
#   native/scripts/stage-help.sh [dir]     default: native/target/release (so `target/release/frameling` finds `target/release/help`)
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
dest=${1:-$root/native/target/release}
mkdir -p "$dest/help"
cp -u "$root"/public/help/*.png "$root"/public/help/*.mp4 "$dest/help/"
echo "$(ls "$dest/help" | wc -l) files in $dest/help"
