#!/bin/bash
# Where the app's main thread spends its time, for a machine where `perf record` is not allowed (perf_event_paranoid 4): a small
# LD_PRELOAD sampler takes the main thread's stack 500 times a CPU-second, and resolve.py names the functions with addr2line.
#
#   native/scripts/perf-sample/run.sh OUTFILE SECONDS|0 app-binary [app arguments]
#
# SECONDS is how long to let the app run before stopping it; 0 means it ends by itself (--perf, --save-test). Run it inside xvfb with
# the NVIDIA variables like every other harness. Then: python3 native/scripts/perf-sample/resolve.py OUTFILE app-binary 25 50
# (25 lines of self time, 50 of time including callees). Needs gcc, and the binary's symbols (the release build keeps them).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=$1; secs=$2; bin=$3; shift 3
lib=${TMPDIR:-/tmp}/libframeling-samp.so
gcc -shared -fPIC -O2 -o "$lib" "$here/sampler.c" -lrt -ldl
export FRAMELING_CONFIG_DIR=$(mktemp -d) FRAMELING_WINDOW=1400x900
printf '{"showWelcome":false}' > "$FRAMELING_CONFIG_DIR/shell.json"
# env, not a prefix on timeout: the sampler must load into the app alone.
if [ "$secs" = 0 ]; then
    env SAMP_OUT="$out" LD_PRELOAD="$lib" "$bin" "$@" > "$out.log" 2>&1
else
    env SAMP_OUT="$out" LD_PRELOAD="$lib" "$bin" "$@" > "$out.log" 2>&1 &
    pid=$!; sleep "$secs"; kill -TERM $pid; wait $pid 2>/dev/null || true
fi
rm -rf "$FRAMELING_CONFIG_DIR"
