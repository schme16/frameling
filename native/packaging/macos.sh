#!/usr/bin/env bash
# Packs the Mac build, on a Mac: Frameling.app (one build for Apple silicon and Intel, macOS 11 or later), as a zip (which is also what
# the updater unpacks) and a disk image to drag it out of. Signed ad hoc, so the first open needs right-click > Open.
#
#   native/packaging/macos.sh <version> <out folder>
#
# Needs the two builds joined with lipo into native/target/universal/frameling (BIN=... names another program), and
# python3 for the icon. Set CODESIGN_IDENTITY to a Developer ID to sign for real instead of ad hoc.
set -euo pipefail
version=${1:?usage: macos.sh <version> <out folder>}
out=$(mkdir -p "${2:?usage: macos.sh <version> <out folder>}" && cd "$2" && pwd)
root=$(cd "$(dirname "$0")/../.." && pwd)
bin=${BIN:-$root/native/target/universal/frameling}
name=frameling-native-$version-macos-universal
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
[ -f "$bin" ] || { echo "No program at $bin." >&2; exit 1; }

app=$work/Frameling.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m755 "$bin" "$app/Contents/MacOS/frameling"
cp -r "$root/public/help" "$app/Contents/Resources/help"
[ -d "$root/native/help" ] && cp "$root"/native/help/* "$app/Contents/Resources/help"/ || true
python3 "$root/native/packaging/make-icons.py" "$root/build/icons" "$work/icons" > /dev/null
cp "$work/icons/frameling.icns" "$app/Contents/Resources/frameling.icns"
sed "s|@VERSION@|$version|g" "$root/native/packaging/Info.plist" > "$app/Contents/Info.plist"
codesign --force --deep --sign "${CODESIGN_IDENTITY:--}" "$app"

# ditto keeps the run bits and any links, and --norsrc leaves out the resource-fork folder a plain zip would add.
ditto -c -k --norsrc --keepParent "$app" "$out/$name.zip"

stage=$work/dmg
mkdir -p "$stage"
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
hdiutil create -volname "Frameling Native" -srcfolder "$stage" -ov -format UDZO "$out/$name.dmg" > /dev/null
ls -l "$out"
