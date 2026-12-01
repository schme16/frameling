#!/bin/bash
# Going live with OBS, Electron and native side by side: Preferences > Streaming opened on the "Going live with OBS" row by its own command
# (OBS connection settings), with the switch on (the address, password and status rows show; OBS is not running, so it says so quietly) and
# with it off (just the switch), in both themes. Both apps run on hidden X displays (never the desktop someone is using). Needs
# `npm run build` in the repo (or APP_ROOT=<a checkout that has dist/>), `cargo build -p fl-app` in native/ (or BIN=), xdotool, ImageMagick.
#
#   native/scripts/obs-ab.sh <outDir>
set -u
out=${1:-brand/ab/native-obs}
root=$(cd "$(dirname "$0")/../.." && pwd)
case "$out" in /*) ;; *) out="$root/$out";; esac; mkdir -p "$out"; out=$(cd "$out" && pwd)
work=$(mktemp -d)
trap '[ -n "${KEEP:-}" ] || rm -rf "$work"' EXIT
W=1400; H=900
export FRAMELING_NO_HELLO=1

native_steps="$work/steps.sh"
cat > "$native_steps" <<'STEPS'
pause 1.5
key ctrl+k
pause 0.8
type "OBS connection settings"
pause 1
key Return
pause 2.5
shot page
STEPS

for theme in dark light; do
  for state in on off; do
    extra=''; [ "$state" = on ] && extra='"obsLink":true'
    (cd "$root/native" && SIZE=${W}x${H} FRAMELING_THEME=$theme SHELL_EXTRA="$extra" OUT="$work/n-$state-$theme" BIN="${BIN:-$root/native/target/debug/frameling}" ./scripts/capture.sh "$native_steps")
    cp "$work/n-$state-$theme/page.png" "$out/obs-$state-$theme-native.png"
    cat > "$work/e-$state.json" <<JSON
[{"wait":800},{"eval":"__frameling.template('bouncing-ball'); true"},{"wait":1500},{"eval":"__frameling.prefs.set({ obsLink: $([ "$state" = on ] && echo true || echo false), showWelcome: false }); true"},{"wait":1200},{"eval":"__frameling.run('stream.obsSettings'); true"},{"wait":1500},{"eval":"(document.querySelector('.obs-panel') || document.querySelector('.ui-pref-switch'))?.scrollIntoView({ block: 'center' }); true"},{"wait":1200}]
JSON
    (cd "${APP_ROOT:-$root}" && SHOT_SHOW=1 SHOT_W=$W SHOT_H=$H xvfb-run -a -s "-screen 0 ${W}x${H}x24" npx electron scripts/shoot.cjs "$work/e-$state-$theme" "ab:cosy:$theme:$work/e-$state.json" >"$work/e.log" 2>&1) || { cat "$work/e.log"; exit 1; }
    cp "$work/e-$state-$theme/ab.png" "$out/obs-$state-$theme-electron.png"
    convert "$out/obs-$state-$theme-electron.png" "$out/obs-$state-$theme-native.png" +append "$out/obs-$state-$theme-side-by-side.png"
  done
done
ls "$out"
