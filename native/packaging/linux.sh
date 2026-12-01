#!/usr/bin/env bash
# Packs the Linux build: an AppImage (one file you make executable and run) and a tarball (for people who'd rather not use one).
# Both carry the help pictures and clips beside the program, where the app looks for them (`app/help/media.rs`: ../share/frameling/help
# from an AppImage, a `help` folder beside the program from the tarball). The fonts are inside the program itself.
#
#   native/packaging/linux.sh <version> <out folder>
#
# Needs `cargo build --release -p fl-app` done in native/ (BIN=... names another program). APPIMAGETOOL=... names a copy of appimagetool;
# without one it is fetched, pinned by version and checked against its checksum before it runs.
set -euo pipefail
version=${1:?usage: linux.sh <version> <out folder>}
out=$(mkdir -p "${2:?usage: linux.sh <version> <out folder>}" && cd "$2" && pwd)
root=$(cd "$(dirname "$0")/../.." && pwd)
bin=${BIN:-$root/native/target/release/frameling}
name=frameling-native-$version-linux-x86_64
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
[ -x "$bin" ] || { echo "No program at $bin: run cargo build --release -p fl-app in native/ first." >&2; exit 1; }
[ -d "$root/public/help" ] || { echo "No help folder at $root/public/help." >&2; exit 1; }

# The tarball: a folder with the program, its help, the licence and a launcher.
dir=$work/$name
mkdir -p "$dir"
install -m755 "$bin" "$dir/frameling"
cp -r "$root/public/help" "$dir/help"
[ -d "$root/native/help" ] && cp "$root"/native/help/* "$dir/help"/ || true
cp "$root/LICENSE" "$dir/"
install -m644 "$root/build/icons/256x256.png" "$dir/frameling-native.png"
# Launched from wherever it is unpacked or from the PATH, so the entry names no folder.
sed 's|@EXEC@|frameling|' "$root/native/packaging/frameling-native.desktop" > "$dir/frameling-native.desktop"
tar -C "$work" -czf "$out/$name.tar.gz" "$name"

# The AppImage.
tool=${APPIMAGETOOL:-}
if [ -z "$tool" ]; then
    tool=$work/appimagetool
    url=https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
    sha=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
    curl -fsSL -o "$tool" "$url"
    echo "$sha  $tool" | sha256sum -c -
    chmod +x "$tool"
fi
app=$work/Frameling.AppDir
install -Dm755 "$bin" "$app/usr/bin/frameling"
mkdir -p "$app/usr/share/frameling"
cp -r "$root/public/help" "$app/usr/share/frameling/help"
[ -d "$root/native/help" ] && cp "$root"/native/help/* "$app/usr/share/frameling/help"/ || true
install -Dm644 "$root/build/icons/256x256.png" "$app/usr/share/icons/hicolor/256x256/apps/frameling-native.png"
install -Dm644 "$root/build/icons/256x256.png" "$app/frameling-native.png"
mkdir -p "$app/usr/share/applications"
sed 's|@EXEC@|frameling|' "$root/native/packaging/frameling-native.desktop" > "$app/usr/share/applications/frameling-native.desktop"
cp "$app/usr/share/applications/frameling-native.desktop" "$app/frameling-native.desktop"
ln -s usr/bin/frameling "$app/AppRun"
# A runner has no FUSE, so the tool unpacks itself instead of mounting itself.
ARCH=x86_64 "$tool" --appimage-extract-and-run "$app" "$out/$name.AppImage"
ls -l "$out/$name".*
