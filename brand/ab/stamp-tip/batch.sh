#!/bin/bash
# On the media server: batch.sh N SCENARIO...   alternates before and after, N runs of each, for each scenario in turn.
N=$1; shift
S=~/frameling-build/st-scripts
for sc in "$@"; do
  for i in $(seq 1 $N); do
    $S/run.sh $S/frameling-before before 1 $sc $i
    $S/run.sh $S/frameling-after after 1 $sc $i
  done
done
