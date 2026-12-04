#!/bin/bash
# One sweep of the stress set: every area alone, on every document, written to one text file per document. Nothing here touches the
# desktop someone is using: every app run is on its own hidden X display and its own throwaway settings folder.
#
#   native/scripts/perf-round.sh DOCDIR OUTDIR [doc-name ...]
#
#   DOCDIR   the folder `perf-corners.sh` filled (small.frameling, small-hist.frameling, vec-stress.frameling, ...)
#   OUTDIR   where the numbers go (OUTDIR/<doc>.txt), plus OUTDIR/machine.txt
#   BIN      the app          (default native/target/release/frameling)
#   EX       the folder holding the engine examples engine-perf and native-perf (default native/target/release/examples)
#   GPU      real (default; the NVIDIA variables are put in front) or soft (FRAMELING_GPU=off: the app asks for the software adapter, llvmpipe)
#   RUNS     how many times the engine steps repeat (default 3)
#   AREAS    which to run, space separated: engine native open save perf onion export (default all)
#
# The areas: `engine` open, undo, redo, a new stroke and a save with the history, no window (engine-perf); `native` open, save,
# scrub, pan and zoom, export a frame (native-perf); `open` the window start to the document on screen (--stats); `save` an end to
# end save with the window running (--save-test); `perf` a scrub of the whole clip, the whole frame each time (--perf); `onion` the
# same with onion skin on; `export` a PNG sequence and an MP4 on the command line.
set -uo pipefail

if [ -z "${FRAMELING_IN_XVFB:-}" ]; then
    export FRAMELING_IN_XVFB=1
    exec xvfb-run -a -s "-screen 0 1600x1000x24" "$0" "$@"
fi

cd "$(dirname "$0")/.."
DOCDIR=$1; OUT=$2; shift 2
BIN=${BIN:-target/release/frameling}
EX=${EX:-target/release/examples}
GPU=${GPU:-real}
RUNS=${RUNS:-3}
AREAS=${AREAS:-engine native open save perf onion export}
mkdir -p "$OUT"
names=("$@")
[ ${#names[@]} -eq 0 ] && names=(small small-hist vec-stress vec-stress-hist long-clip symbols-300 pix-stress vec-big layers-300)
if [ "$GPU" = real ]; then export __NV_PRIME_RENDER_OFFLOAD=1 __GLX_VENDOR_LIBRARY_NAME=nvidia; else unset __NV_PRIME_RENDER_OFFLOAD __GLX_VENDOR_LIBRARY_NAME; export FRAMELING_GPU=off; fi

WORK=$(mktemp -d)
conf=$WORK/config; mkdir -p "$conf"; printf '{"showWelcome":false}' > "$conf/shell.json"
# A drawing whose file carries undo steps asks, the first time it is saved, whether to keep them: answered here so a run never waits.
printf '{"save.history":"keep"}' > "$conf/choices.json"
trap 'rm -rf "$WORK"' EXIT
want() { [[ " $AREAS " == *" $1 "* ]]; }
clean() { grep -v "libEGL\|^\[" ; }

{
    echo "date: $(date -Is)"; echo "gpu mode: $GPU"; echo "cpu: $(lscpu | sed -n 's/^Model name: *//p')"; echo "cores: $(nproc)"
    echo "load at start: $(cut -d' ' -f1-3 /proc/loadavg)"
    echo "git: $(git -C .. rev-parse --short HEAD) $(git -C .. status --short | wc -l) changed files"
} > "$OUT/machine.txt" 2>&1


# Runs the app for `secs` seconds (or until it ends) and prints what it said.
app() {
    local secs=$1; shift
    FRAMELING_CONFIG_DIR="$conf" FRAMELING_WINDOW=1400x900 "$BIN" "$@" > "$WORK/app.log" 2>&1 &
    local pid=$!
    for ((i = 0; i < secs * 4; i++)); do kill -0 $pid 2>/dev/null || break; sleep 0.25; done
    kill $pid 2>/dev/null; wait $pid 2>/dev/null
    clean < "$WORK/app.log"
}

{ app 4 --stats | grep -m1 "^adapter"; } >> "$OUT/machine.txt"

for n in "${names[@]}"; do
    doc="$DOCDIR/$n.frameling"
    [ -f "$doc" ] || { echo "no $doc" >&2; continue; }
    out="$OUT/$n.txt"
    { echo "== $n  ($(du -k "$doc" | cut -f1) KiB)  gpu=$GPU  load $(cut -d' ' -f1 /proc/loadavg)"; } > "$out"
    if want engine; then
        deep=0; [[ "$n" == *-hist ]] && deep=2000
        { echo "-- engine (deep $deep)"; "$EX/engine-perf" engine "$doc" "$RUNS" "$deep" 2>&1; } >> "$out"
    fi
    if want native; then
        { echo "-- native-perf"; "$EX/native-perf" "$doc" all "$RUNS" 2>&1 | cut -c1-200; } >> "$out"
    fi
    if want open; then
        { echo "-- open in the window (--stats)"; app 9 --stats "$doc" | grep -E "^(adapter|first frame|first picture|opened|document|redraws)" | awk '!(/^first frame/ && seen++)' | cut -c1-400; } >> "$out"
    fi
    if want save; then
        { echo "-- save end to end (--save-test)"; app 60 --stats --save-test "$WORK/saved.frameling" "$doc" | grep -E "^save-test"; rm -f "$WORK/saved.frameling"; } >> "$out"
    fi
    if want perf; then
        { echo "-- scrub the whole clip (--perf)"; app 120 --perf "$doc" | grep -E "^(perf|prof):" | cut -c1-500; } >> "$out"
    fi
    if want onion; then
        { echo "-- scrub with onion skin on (--perf --onion)"; app 120 --perf --onion "$doc" | grep -E "^(perf|prof):" | cut -c1-500; } >> "$out"
    fi
    if want export; then
        { echo "-- export (command line)"
          s=$(date +%s.%N); "$BIN" "$doc" --export "$WORK/seq.zip" --format pngseq > "$WORK/exp.log" 2>&1; e=$(date +%s.%N)
          echo "png sequence: $(echo "$e - $s" | bc) s  ($(du -k "$WORK/seq.zip" 2>/dev/null | cut -f1) KiB)  $(tail -c 140 "$WORK/exp.log" | tr '\r' '\n' | tail -1)"; rm -f "$WORK/seq.zip"
          s=$(date +%s.%N); "$BIN" "$doc" --export "$WORK/out.mp4" > "$WORK/exp.log" 2>&1; e=$(date +%s.%N)
          echo "mp4: $(echo "$e - $s" | bc) s  ($(du -k "$WORK/out.mp4" 2>/dev/null | cut -f1) KiB)  $(tail -c 140 "$WORK/exp.log" | tr '\r' '\n' | tail -1)"; rm -f "$WORK/out.mp4"; } >> "$out"
    fi
    cat "$out"
done
