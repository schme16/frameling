#!/usr/bin/env bash
# Runs every engine variant: quality pictures, then the stress benchmark. Usage: ./run_all.sh quality|bench [only-name]
# Run it on a quiet machine: nothing else heavy should be using the CPU or the card.
set -u
cd "$(dirname "$0")"
MODE=${1:-quality}
ONLY=${2:-}
T=./target/release
run() { # name, env..., binary
  local name=$1; shift
  if [ -n "$ONLY" ] && [ "$ONLY" != "$name" ]; then return; fi
  echo "### $name"
  env "$@" "$MODE" out/$MODE-$name 2>&1 | grep -v "^vulkan device\|^adapter:" | tail -${TAIL:-30}
}
run tiny-skia          X=1 $T/e-tinyskia
run tiny-skia-linear   BK_LINEAR=1 $T/e-tinyskia
run truth-8x          BK_SUPER=8 $T/e-tinyskia
run vello_cpu          X=1 $T/e-vellocpu
run vello_cpu-1t       BK_THREADS=0 $T/e-vellocpu
run vello_cpu-f32      BK_F32=1 $T/e-vellocpu
run vello              X=1 $T/e-vello
run vello-msaa16       BK_AA=msaa16 $T/e-vello
run vello_hybrid       X=1 $T/e-hybrid
run skia-cpu           BK_BACKEND=cpu $T/e-skia
run skia-cpu-f16       BK_BACKEND=cpu-f16 $T/e-skia
run skia-ganesh        BK_BACKEND=ganesh $T/e-skia
run skia-ganesh-msaa4  BK_BACKEND=ganesh-msaa4 $T/e-skia
run skia-graphite      BK_BACKEND=graphite $T/e-skia
run femtovg            X=1 $T/e-femtovg
run cairo              X=1 $T/e-cairo
