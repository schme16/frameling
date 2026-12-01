#!/usr/bin/env bash
# Packs the Windows build, from Git Bash on a Windows machine: a zip (the program, its help and the licence in a folder, which is also
# what the updater unpacks) and an installer (per person, so no administrator and the updater can replace the program).
#
#   native/packaging/windows.sh <version> <out folder>
#
# Needs `cargo build --release -p fl-app` done in native/ (BIN=... names another program), 7-Zip, and NSIS
# (makensis) for the installer. FRAMELING_ICO=... names the icon (make-icons.py writes one).
set -euo pipefail
version=${1:?usage: windows.sh <version> <out folder>}
out=$(mkdir -p "${2:?usage: windows.sh <version> <out folder>}" && cd "$2" && pwd)
root=$(cd "$(dirname "$0")/../.." && pwd)
bin=${BIN:-$root/native/target/release/frameling.exe}
name=frameling-native-$version-windows-x86_64
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
[ -f "$bin" ] || { echo "No program at $bin." >&2; exit 1; }

dir=$work/$name
mkdir -p "$dir"
cp "$bin" "$dir/frameling.exe"
cp -r "$root/public/help" "$dir/help"
[ -d "$root/native/help" ] && cp "$root"/native/help/* "$dir/help"/ || true
cp "$root/LICENSE" "$dir/LICENSE"
# Signed first (when a certificate was given), so what is zipped and what the installer carries are the same signed program.
if [ -n "${SIGN_COMMAND:-}" ]; then eval "$SIGN_COMMAND \"\$(cygpath -w \"$dir/frameling.exe\")\""; fi
(cd "$work" && 7z a -tzip -mx=6 "$out/$name.zip" "$name" > /dev/null)

nsis=$(command -v makensis || true)
[ -n "$nsis" ] || nsis="/c/Program Files (x86)/NSIS/makensis.exe"
if [ -x "$nsis" ]; then
    icon=${FRAMELING_ICO:-}
    if [ -z "$icon" ]; then
        py=$(command -v python3 || command -v python)
        "$py" "$root/native/packaging/make-icons.py" "$root/build/icons" "$work/icons" > /dev/null
        icon=$work/icons/frameling.ico
    fi
    "$nsis" -V2 "-DVERSION=$version" "-DSRC=$(cygpath -w "$dir")" "-DOUT=$(cygpath -w "$out/$name-setup.exe")" "-DICON=$(cygpath -w "$icon")" "$(cygpath -w "$root/native/packaging/windows.nsi")"
    if [ -n "${SIGN_COMMAND:-}" ]; then eval "$SIGN_COMMAND \"\$(cygpath -w \"$out/$name-setup.exe\")\""; fi
else
    echo "NSIS isn't installed here, so only the zip was made." >&2
fi
ls -l "$out"
