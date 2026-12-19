#!/bin/bash
# On the media server: run.sh BIN TAG N SCENARIO [FROM]   (SCENARIO: stamp | stamp3 | nib | bristle | along | edged | tooth | mirror-stamp3)
# Each run holds the timing lock exclusively, records the load and five seconds of GPU use, and keeps the app's whole log.
BIN=$1; TAG=$2; N=$3; SC=$4; FROM=${5:-1}
SCR=~/frameling-build/bl-scripts
OUT=~/frameling-build/bl-out; mkdir -p $OUT
export DOC=$SCR/small.frameling WINDOW=1400x900 OX=200 OY=30 SCRIBBLE_N=${SCRIBBLE_N:-5000} BIN
case $SC in
  mirror-*) export PRE_KEYS="shift+m shift+m shift+m"; export TOOLS_JSON=$SCR/tools-${SC#mirror-}.json ;;
  *) export TOOLS_JSON=$SCR/tools-$SC.json ;;
esac
for i in $(seq $FROM $((FROM + N - 1))); do
  f=$OUT/$TAG-$SC-$i
  flock -x ~/frameling-build/time.lock bash -c "
    { date +%T; uptime; } > $f.load
    ( sleep 14; nvidia-smi dmon -s u -c 5 > $f.gpu 2>&1 ) &
    G=\$!
    export KEEP_LOG=$f.log
    cd $SCR && timeout ${RUN_TIMEOUT:-1200} scripts/draw-measure.sh > $f.out 2>&1
    wait \$G
    cp $SCR/target/captures/draw-measure.png $f.png 2>/dev/null
  "
  echo "$TAG $SC run $i done"
done
