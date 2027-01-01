#!/bin/bash
# Run the issued module and the three comparison workloads with no board.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
bench=$(cd "$here/../.." && pwd)
source "$here/../hosted_build.sh"
hosted_empty_dir "$1"
out=$(cd "$1" && pwd)
src=${BVM_MPY_DIR:?local MicroPython v1.29.0 checkout}
commit=0fd6c573ea815774668bbb16b8e197c8822368b2
hosted_git_source "$src" "$commit"
hosted_git_export "$src" "$commit" "$out/mp"
"${BVM_BENCH_HOST:?bvm-bench executable}" emit "$out/emit" sensor_loop

# Compile the production binding into the Unix interpreter. Replace only the
# hardware-facing port and board name with the synthetic clock/command driver.
stage="$out/usermods/bvmbench"
mkdir -p "$stage"
cp "$here/../micropython/bvmbench/"* "$stage/"
cp "$bench/core/"{bench_core.c,bench_core.h,bench_port.h,bench_result.h} "$stage/"
cp "$out/emit/bvm_native.h" "$stage/"
cp "$here/virtual_port.c" "$stage/bench_port_micropython.c"
printf '#define BVM_BENCH_BOARD_PICO 1\n#define BVM_BENCH_SENSOR 1\n' > "$stage/bench_board.h"
sed 's/#define BENCH_BOARD "pico"/#define BENCH_BOARD "virtual"/' \
  "$here/../micropython/bvmbench/bench_config.h" > "$stage/bench_config.h"
make -C "$out/mp/ports/unix" -j4 VARIANT=minimal BUILD=build-sealed \
  MICROPY_PY_THREAD=1 USER_C_MODULES="$out/usermods"
exe="$out/mp/ports/unix/build-sealed/micropython"
python3 -B "$here/verify.py" "$out/emit" "$exe"
python3 -B "$here/verify_binding.py" "$exe" "$out/emit" "$out/trace"
