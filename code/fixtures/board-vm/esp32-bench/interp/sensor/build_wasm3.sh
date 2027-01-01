#!/bin/bash
# The sensor arm is isolated from the GPIO-only BVM21 suite and its manifest.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
bench=$(cd "$here/../.." && pwd)
source "$here/../hosted_build.sh"
board=$1
case "$board" in virtual|pico|uno_r4|esp32) ;; *) exit 2 ;; esac
hosted_empty_dir "$2"
out=$(cd "$2" && pwd)
src=${BVM_WASM3_DIR:?wasm3 v0.9.0}
want=0cd38327f0c721e75172f4f1eeb55854dc0517af
hosted_git_source "$src" "$want"
hosted_git_export "$src" "$want" "$out/vendor" source
dir=$out/hosted
mkdir -p "$dir/wasm3"
"${BVM_WASI_SDK:?WASI SDK 35}/bin/clang" --target=wasm32-unknown-unknown -mcpu=mvp \
  -ffreestanding -O2 -nostdlib -Wl,--no-entry -Wl,-z,stack-size=0 \
  -Wl,--initial-memory=0 -Wl,--strip-all "$bench/handwritten/sensor_loop.c" -o "$out/module.wasm"
python3 -I - "$here/../wasm" "$out" <<'PY'
from pathlib import Path
import sys
sys.path.insert(0,sys.argv[1])
import wasm_module
root=Path(sys.argv[2])
data=(root/"module.wasm").read_bytes()
issues=wasm_module.problems(data,sensor=True)
if issues:
    raise SystemExit(str(issues))
(root/"hosted/bvm_wasm_module.h").write_text(wasm_module.header(data,False))
PY
cp "$out/vendor/source/"*.h "$dir/wasm3/"
for name in m3_bind m3_code m3_compile m3_core m3_env m3_exec m3_function m3_info m3_module m3_parse m3_validate; do
  cp "$out/vendor/source/$name.c" "$dir/wasm3/"
  cat > "$dir/hosted_wasm3_$name.c" <<C
#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC optimize ("O3")
#endif
#include "bvm_wasm_config.h"
#include "wasm3/$name.c"
C
done
cp "$here/wasm3_sensor.c" "$dir/bench_workload.c"
echo '#pragma once' > "$dir/bvm_wasm_config.h"
if [[ "$board" == pico ]]; then
  cat >> "$dir/bvm_wasm_config.h" <<'C'
#define d_m3CascadedOpcodes 0
#define d_m3VerboseErrorMessages 0
#define d_m3MaxConstantTableSize 64
#define d_m3MaxFunctionStackHeight 128
#define d_m3MaxNativeStack 0
#define d_m3CodePageAlignSize 1024
#define d_m3FixedHeap (48 * 1024)
C
fi
shasum -a 256 "$out/module.wasm"
if [[ "$board" != virtual ]]; then
  BVM_BENCH_HOSTED_DIR="$dir" BVM_BENCH_HOSTED_MODE=wasm3_interp \
    BVM_BENCH_DISPATCH='^op_ContinueLoopIf(\..*)?$' \
    "$bench/build.sh" "$board" hosted sensor_loop "$out/image"
fi
