#!/bin/bash
# BVM21: build one board's images for one WebAssembly runtime.
#
#   build_wasm.sh <runtime> <board> <emit-dir> <out-dir>
#
# <runtime>  wasm3          wasm3 v0.9.0, its interpreter
#            wamr_classic   WAMR 2.4.6, classic interpreter
#            wamr_fast      WAMR 2.4.6, fast interpreter
#            wamr_aot       WAMR 2.4.6, the module compiled ahead of time by
#                           wamrc to the board's machine code, run by WAMR's
#                           AOT loader (Board VM's ejection to C, for wasm)
# <board>    esp32 | pico | uno_r4
# <emit-dir> where `bvm-bench emit` wrote bvm_native.h
#
# For each workload (toggle, mix, pulse) this compiles workloads/<wl>.c once
# to a freestanding wasm32 module with the WASI SDK, checks the module
# (wasm_module.py), and builds a firmware image with ../../build.sh in its
# "hosted" mode: the BVM20 bench core and the board's BVM20 port, with
# bench_workload() running the module under the runtime (hosts/). Every
# effect is therefore timed by exactly the code that times Board VM's.
#
# Writes into <out-dir>:
#   <wl>/module.wasm      the module (and <wl>/module.aot for wamr_aot)
#   <wl>/hosted/          what build.sh staged beside the core
#   <wl>/image/           build.sh's output: image, footprint.txt
#   control-mix255/       the same three for the flashed control: mix run
#                         255 times instead of 256 (../controls.py)
#   runtime-src/          the runtime's tracked sources at the pinned
#                         commit (git archive), the only copy staged from
#   images.sha256         SHA-256 of every file ../../flash.sh writes for
#                         each image (sweep.py's FLASHED_FILES)
#   firmware.sha256       SHA-256 of images.sha256: the one hash a run
#                         records for the set (sweep_common.start_run)
#   build.txt             sources, SDK and settings, for record_env.sh
#
# Inputs, all required:
#   BVM_WASI_SDK      wasi-sdk-35.0 (its VERSION file is checked)
#   BVM_WASM3_DIR     a wasm3 checkout at v0.9.0                [wasm3]
#   BVM_WAMR_DIR      a wasm-micro-runtime checkout at WAMR-2.4.6 [wamr_*]
#   BVM_WAMRC         wamrc 2.4.6                                [wamr_aot]
#   and build.sh's own (BVM_BENCH_HOST, BVM_ESP32_TOOLS, ...).
#   BVM_BENCH_BUILD   the image builder; default ../../build.sh. Tests
#                     pass a stand-in to check this script's own refusals.
#                     Set, it fails closed: a warning on stderr,
#                     firmware.sha256 holds `test-stand-in-builder` (not a
#                     digest, so sweep.py refuses to flash the set) and
#                     build.txt says builder=override.
#
# Neither checkout is edited, and neither is read directly: the runtime's
# sources are exported from the pinned commit with `git archive` into
# <out-dir>/runtime-src/, so no edit and no untracked or ignored file in the
# checkout can reach the build, and copied from there into <wl>/hosted/. Each runtime source is compiled through a one-line wrapper
# (hosted_<runtime>_<file>.c) that sets the optimisation level the runtime's
# own embedded builds use (-O3: wasm3's ESP32 and Arduino examples, WAMR's
# release builds) with `#pragma GCC optimize`, so the bench's own files keep
# the board's flags, exactly as in BVM20's builds.
set -euo pipefail
# Every build runs with the network denied (BVM21a, nonet.sh): re-run this
# script inside the wrapper unless the network is already unreachable. If the
# wrapper cannot set the sandbox up, it exits and nothing is built.
nonet="$(cd "$(dirname "$0")" && pwd)/../../nonet.sh"
"$nonet" --check || exec "$nonet" /bin/bash "$0" "$@"
if [[ $# -ne 4 ]]; then
    echo "usage: build_wasm.sh <wasm3|wamr_classic|wamr_fast|wamr_aot> <esp32|pico|uno_r4> <emit-dir> <out-dir>" >&2
    exit 2
fi
runtime=$1 board=$2
# dispatch: the function whose placement is recorded. wasm3 has no one loop:
# each operation is a function, and ContinueLoopIf is the back edge every
# iteration of the workloads takes.
case "$runtime" in
    wasm3) mode_name=wasm3_interp dispatch='^op_ContinueLoopIf(\..*)?$' ;;
    wamr_classic | wamr_fast | wamr_aot)
        mode_name=$runtime dispatch='^wasm_interp_call_func_bytecode(\..*)?$' ;;
    *) echo "build_wasm.sh: runtime $runtime is not wasm3, wamr_classic, wamr_fast or wamr_aot" >&2; exit 2 ;;
esac
case "$board" in esp32 | pico | uno_r4) ;; *) echo "build_wasm.sh: bad board $board" >&2; exit 2 ;; esac
here=$(cd "$(dirname "$0")" && pwd)
bench=$(cd "$here/../.." && pwd)

# ----- Pinned inputs: every version a replicator needs, checked here ---------
wasi=$(cd "${BVM_WASI_SDK:?set BVM_WASI_SDK to wasi-sdk-35.0}" && pwd)
wasi_version=$(head -1 "$wasi/VERSION")
if [[ $wasi_version != 35.0* ]]; then
    echo "build_wasm.sh: $wasi is WASI SDK ${wasi_version:-of unknown version}, not 35.0" >&2
    exit 1
fi
case "$runtime" in
wasm3)
    src=$(cd "${BVM_WASM3_DIR:?set BVM_WASM3_DIR to a wasm3 v0.9.0 checkout}" && pwd)
    want=0cd38327f0c721e75172f4f1eeb55854dc0517af # tag v0.9.0
    ;;
wamr_*)
    src=$(cd "${BVM_WAMR_DIR:?set BVM_WAMR_DIR to a WAMR-2.4.6 checkout}" && pwd)
    want=0fa421193212b3fb45c7f59ec53662cc2851fcc7 # tag WAMR-2.4.6
    ;;
esac
got=$(git -C "$src" rev-parse HEAD)
if [[ $got != "$want" ]]; then
    echo "build_wasm.sh: $src is at $got, not $want" >&2
    exit 1
fi
# A tag's commit is not the whole story: an edited checkout must not pass.
if [[ -n $(git -C "$src" status --porcelain --untracked-files=no) ]]; then
    echo "build_wasm.sh: $src has local changes" >&2
    exit 1
fi
if [[ $runtime == wamr_aot ]]; then
    wamrc=${BVM_WAMRC:?set BVM_WAMRC to wamrc 2.4.6}
    wamrc_version=$("$wamrc" --version 2>&1 | head -1)
    [[ $wamrc_version == *2.4.6* ]] \
        || { echo "build_wasm.sh: $wamrc is '$wamrc_version', not 2.4.6" >&2; exit 1; }
fi

emit=$(cd "$3" && pwd)
[[ -f $emit/bvm_native.h ]] || { echo "build_wasm.sh: no bvm_native.h in $3" >&2; exit 1; }
mkdir -p "$4"
out=$(cd "$4" && pwd)
# This script deletes and rewrites <wl>/ and its records inside <out-dir>,
# so it only works in a directory it made itself (marked below) or an empty
# one, as build.sh does. The listing is assigned on its own line so that
# set -e stops the script if ls fails.
marker="$out/.bvm-wasm-build"
if [[ ! -e "$marker" ]]; then
    contents=$(ls -A "$out")
    if [[ -n "$contents" ]]; then
        echo "$out is not empty and is not a build_wasm.sh output directory; refusing to write there" >&2
        exit 2
    fi
    echo "made by build_wasm.sh; safe for it to rewrite" > "$marker"
fi
# No input may sit inside <out-dir>, where this script deletes. Compared by
# file identity (-ef) all the way up, so symlinks, `..` and the
# case-insensitive macOS file system cannot hide a match.
inside_out() {
    local p
    p=$(cd -P "$1" && pwd -P)
    while :; do
        [[ $p -ef $out ]] && return 0
        [[ $p == / ]] && return 1
        p=$(dirname "$p")
    done
}
for input in "$src" "$wasi" "$emit" "$here"; do
    if inside_out "$input"; then
        echo "build_wasm.sh: $input is inside $out, where this build deletes" >&2
        exit 2
    fi
done
rm -rf "$out/toggle" "$out/mix" "$out/pulse" "$out/control-mix255" "$out/images.sha256" \
    "$out/firmware.sha256" "$out/build.txt" "$out/footprint.txt" "$out/runtime-src"

# The runtime's sources, exactly as the pinned commit holds them. Replace
# refs are ignored (GIT_NO_REPLACE_OBJECTS) and no line endings are
# converted (core.autocrlf=false). The checkout's own .git directory (its
# config, and attributes in .git/info/attributes) is trusted: it was
# cloned by us from the project's tag, and git archive still reads it.
tree="$out/runtime-src"
mkdir -p "$tree"
case "$runtime" in
    wasm3) part=source ;;
    wamr_*) part=core ;;
esac
GIT_NO_REPLACE_OBJECTS=1 git -C "$src" -c core.autocrlf=false \
    archive --format=tar "$want" -- "$part" | tar -x -f - -C "$tree"

# The image builder. A stand-in (BVM_BENCH_BUILD, for tests) must never
# pass for a real build: it is announced, recorded without its path, and
# its set's firmware.sha256 is a marker no images.sha256 can hash to.
if [[ -n ${BVM_BENCH_BUILD:-} ]]; then
    builder=$BVM_BENCH_BUILD
    builder_kind=override
    echo "build_wasm.sh: WARNING: BVM_BENCH_BUILD replaces build.sh;" \
        "this set is a test stand-in and sweep.py will refuse it" >&2
else
    builder=$bench/build.sh
    builder_kind=build.sh
fi

# The optimisation level of the runtime's sources (see the header).
opt=${BVM_WASM_OPT:-3}
[[ $opt =~ ^(0|1|2|3|s)$ ]] || { echo "build_wasm.sh: BVM_WASM_OPT must be 0-3 or s" >&2; exit 2; }

# ----- The runtime's sources and configuration for this board ---------------
# stage_runtime <hosted-dir>: copy the runtime's sources into <hosted-dir>
# and write its wrappers and bvm_wasm_config.h.
stage_runtime() {
    local dir=$1 f name
    case "$runtime" in
    wasm3)
        mkdir -p "$dir/wasm3"
        cp "$tree/source/"*.h "$dir/wasm3/"
        # The interpreter, without its WASI and libc bindings: a workload
        # imports nothing but the five bvm effects.
        for name in m3_bind m3_code m3_compile m3_core m3_env m3_exec m3_function \
            m3_info m3_module m3_parse m3_validate; do
            cp "$tree/source/$name.c" "$dir/wasm3/"
            cat > "$dir/hosted_wasm3_$name.c" <<C
/* Generated by build_wasm.sh: wasm3's source/$name.c at -O$opt (see there). */
#pragma GCC optimize ("O$opt")
#include "bvm_wasm_config.h"
#include "wasm3/$name.c"
C
        done
        cp "$here/hosts/wasm3_host.c" "$dir/bench_workload.c"
        {
            echo "/* Generated by build_wasm.sh: wasm3's configuration on $board. */"
            echo "#ifndef BVM_WASM_CONFIG_H"
            echo "#define BVM_WASM_CONFIG_H"
            case "$board" in
            esp32 | uno_r4)
                echo "/* Arduino builds define ARDUINO (and ESP32 on the ESP32), which"
                echo "   select wasm3's own embedded defaults (m3_config_platforms.h):"
                echo "   1 KiB code pages, no cascaded opcodes, terse errors, malloc."
                echo "   On the ESP32 wasm3 also places its operations in IRAM. */"
                ;;
            pico)
                echo "/* The Pico's port is not an Arduino build, so wasm3 would pick its"
                echo "   desktop defaults (32 KiB code pages). These are the embedded"
                echo "   defaults the Arduino boards get (m3_config_platforms.h), and,"
                echo "   with no malloc in the bench's Rust port, wasm3's fixed heap. */"
                echo "#define d_m3CascadedOpcodes 0"
                echo "#define d_m3VerboseErrorMessages 0"
                echo "#define d_m3MaxConstantTableSize 64"
                echo "#define d_m3MaxFunctionStackHeight 128"
                echo "#define d_m3MaxNativeStack 0"
                echo "#define d_m3CodePageAlignSize 1024"
                echo "#define d_m3FixedHeap (48 * 1024)"
                ;;
            esac
            echo "#define BVM_WASM3_STACK_BYTES 1024u"
            echo "#endif"
        } > "$dir/bvm_wasm_config.h"
        ;;
    wamr_classic | wamr_fast)
        # WAMR's own source list for an ESP-IDF interpreter build, as its
        # build-scripts/runtime_lib.cmake gives it (WAMR_BUILD_PLATFORM
        # esp-idf, WAMR_BUILD_TARGET XTENSA, no AOT, no libc builtins or
        # WASI): the sources keep WAMR's layout, so their relative includes
        # work, and hosted_include_dirs.txt gives the include directories
        # that cmake file sets.
        [[ $board == esp32 ]] || { echo "build_wasm.sh: WAMR is built for the ESP32 only" >&2; exit 1; }
        local interp=classic fast=0
        [[ $runtime == wamr_fast ]] && interp=fast fast=1
        mkdir -p "$dir/wamr"
        cp -R "$tree/core" "$dir/wamr/"
        for f in \
            core/shared/platform/esp-idf/espidf_clock.c \
            core/shared/platform/esp-idf/espidf_file.c \
            core/shared/platform/esp-idf/espidf_malloc.c \
            core/shared/platform/esp-idf/espidf_memmap.c \
            core/shared/platform/esp-idf/espidf_platform.c \
            core/shared/platform/esp-idf/espidf_socket.c \
            core/shared/platform/esp-idf/espidf_thread.c \
            core/shared/platform/common/libc-util/libc_errno.c \
            core/shared/mem-alloc/ems/ems_alloc.c \
            core/shared/mem-alloc/ems/ems_gc.c \
            core/shared/mem-alloc/ems/ems_hmu.c \
            core/shared/mem-alloc/ems/ems_kfc.c \
            core/shared/mem-alloc/mem_alloc.c \
            core/shared/utils/bh_assert.c \
            core/shared/utils/bh_bitmap.c \
            core/shared/utils/bh_common.c \
            core/shared/utils/bh_hashmap.c \
            core/shared/utils/bh_leb128.c \
            core/shared/utils/bh_list.c \
            core/shared/utils/bh_log.c \
            core/shared/utils/bh_queue.c \
            core/shared/utils/bh_vector.c \
            core/shared/utils/runtime_timer.c \
            core/iwasm/common/wasm_application.c \
            core/iwasm/common/wasm_blocking_op.c \
            core/iwasm/common/wasm_c_api.c \
            core/iwasm/common/wasm_exec_env.c \
            core/iwasm/common/wasm_loader_common.c \
            core/iwasm/common/wasm_memory.c \
            core/iwasm/common/wasm_native.c \
            core/iwasm/common/wasm_runtime_common.c \
            core/iwasm/common/wasm_shared_memory.c \
            "core/iwasm/interpreter/wasm_interp_$interp.c" \
            core/iwasm/interpreter/wasm_loader.c \
            core/iwasm/interpreter/wasm_runtime.c; do
            name=$(basename "$f" .c)
            cat > "$dir/hosted_wamr_$name.c" <<C
/* Generated by build_wasm.sh: WAMR's $f at -O$opt (see there). */
#pragma GCC optimize ("O$opt")
#include "bvm_wasm_config.h"
#include "wamr/$f"
C
        done
        # The Xtensa call trampoline WAMR calls native functions through
        # (the five bvm imports). .S: the sketch build assembles it.
        cp "$tree/core/iwasm/common/arch/invokeNative_xtensa.s" "$dir/hosted_wamr_invokeNative_xtensa.S"
        printf '%s\n' wamr/core/iwasm/interpreter wamr/core/iwasm/include \
            wamr/core/shared/platform/esp-idf wamr/core/shared/platform/include \
            wamr/core/shared/platform/common/libc-util wamr/core/shared/mem-alloc \
            wamr/core/iwasm/common wamr/core/shared/utils > "$dir/hosted_include_dirs.txt"
        cp "$here/hosts/wamr_host.c" "$dir/bench_workload.c"
        cat > "$dir/bvm_wasm_config.h" <<C
/* Generated by build_wasm.sh: WAMR's configuration, $interp interpreter,
   on the ESP32. These are the definitions WAMR's cmake build gives an
   ESP-IDF Xtensa interpreter build (build-scripts/config_common.cmake and
   the esp-idf component), so every WAMR file and the host agree. */
#ifndef BVM_WASM_CONFIG_H
#define BVM_WASM_CONFIG_H
#define BH_PLATFORM_ESP_IDF 1
#define BUILD_TARGET_XTENSA 1
#define WASM_ENABLE_INTERP 1
#define WASM_ENABLE_FAST_INTERP $fast
#define WASM_ENABLE_AOT 0
#define WASM_ENABLE_JIT 0
#define WASM_ENABLE_LIBC_BUILTIN 0
#define WASM_ENABLE_LIBC_WASI 0
#define WASM_ENABLE_MULTI_MODULE 0
#define WASM_ENABLE_BULK_MEMORY 1
#define WASM_ENABLE_SHARED_MEMORY 0
#define WASM_ENABLE_MINI_LOADER 0
#define WASM_DISABLE_HW_BOUND_CHECK 0
#define WASM_DISABLE_STACK_HW_BOUND_CHECK 0
#define WASM_DISABLE_WAKEUP_BLOCKING_OP 0
#define WASM_GLOBAL_HEAP_SIZE 10485760
#define WASM_ENABLE_QUICK_AOT_ENTRY 0
#define WASM_ENABLE_AOT_INTRINSICS 0
#define WASM_ENABLE_SHRUNK_MEMORY 1
#define WASM_ENABLE_EXTENDED_CONST_EXPR 0
#define BH_MALLOC wasm_runtime_malloc
#define BH_FREE wasm_runtime_free
#define BVM_WAMR_STACK_BYTES 1024u
#endif
C
        ;;
    *)
        echo "build_wasm.sh: $runtime cannot be built: see README.md" >&2
        exit 1
        ;;
    esac
}

# ----- One image per workload, and one for the control -------------------------
clang="$wasi/bin/clang"
images="toggle mix pulse control-mix255"
for image in $images; do
    # The control is mix in every way but the one its name says.
    wl=$image defines=""
    [[ $image == control-mix255 ]] && wl=mix defines=-DBVM_MIX_ITERATIONS=255
    dir="$out/$image"
    mkdir -p "$dir/hosted" "$dir/image"
    # Freestanding wasm32 (no WASI, no C library), MVP features only, no
    # stack (-z stack-size=0) and no initial memory: the workloads keep
    # every value in locals. --strip-all drops the name and producers
    # sections, which no runtime reads.
    "$clang" --target=wasm32-unknown-unknown -mcpu=mvp -O2 -nostdlib \
        -Wl,--no-entry -Wl,-z,stack-size=0 -Wl,--initial-memory=0 -Wl,--strip-all \
        ${defines:+"$defines"} -I "$here/workloads" -o "$dir/module.wasm" "$here/workloads/$wl.c"
    # WAMR's loader writes into the module buffer as it loads; wasm3 only reads.
    writable=""
    [[ $runtime == wamr_* ]] && writable=--writable
    python3 -I "$here/wasm_module.py" header "$dir/module.wasm" "$dir/hosted/bvm_wasm_module.h" $writable
    stage_runtime "$dir/hosted"
    BVM_BENCH_HOSTED_DIR="$dir/hosted" BVM_BENCH_HOSTED_MODE="$mode_name" \
        BVM_BENCH_DISPATCH="$dispatch" \
        "$builder" "$board" hosted "$wl" "$dir/image" > "$dir/build.log" 2>&1 \
        || { tail -30 "$dir/build.log" >&2; echo "build_wasm.sh: $board $image failed" >&2; exit 1; }
    # Every file flash.sh writes to the board for this image: sweep.py
    # flashes it only if each one still has the hash recorded here.
    case "$board" in
        esp32) flashed="bvm_bench.ino.bootloader.bin bvm_bench.ino.partitions.bin boot_app0.bin bvm_bench.ino.bin" ;;
        uno_r4) flashed="bvm_bench.ino.bin" ;;
        pico) flashed="bvm_bench.elf" ;;
    esac
    for f in $flashed; do
        # On its own line, so set -e stops the build if the file is missing
        # (a failed command inside an echo's argument would not), and
        # checked, so no line without a digest is ever written.
        digest=$(shasum -a 256 < "$dir/image/$f" | cut -c1-64)
        if [[ ! $digest =~ ^[0-9a-f]{64}$ ]]; then
            echo "build_wasm.sh: no SHA-256 for $dir/image/$f" >&2
            exit 1
        fi
        echo "$digest  $image/image/$f" >> "$out/images.sha256"
    done
    echo "$board $runtime $image: $(grep -E '^(program_bytes|static_ram_bytes)=' "$dir/image/footprint.txt" | paste -sd' ' -)"
done
if [[ $builder_kind == override ]]; then
    echo "test-stand-in-builder" > "$out/firmware.sha256"
else
    set_digest=$(shasum -a 256 < "$out/images.sha256" | cut -c1-64)
    if [[ ! $set_digest =~ ^[0-9a-f]{64}$ ]]; then
        echo "build_wasm.sh: no SHA-256 for $out/images.sha256" >&2
        exit 1
    fi
    echo "$set_digest" > "$out/firmware.sha256"
fi

# ----- How the set was built, for the sweep -----------------------------------
# One footprint.txt for the set (sweep_common.read_build). The images, the
# control's too, must agree on the flash clock, read mode and ESP-IDF release: they are one
# engine's figures.
{
    echo "engine=$runtime"
    echo "opt_flags=runtime:-O$opt,c:-Os"
    for key in flash_hz flash_mode idf_version dispatch_region; do
        value=""
        for image in $images; do
            one=$(sed -n "s/^$key=//p" "$out/$image/image/footprint.txt")
            if [[ -z "$one" || ( -n "$value" && "$one" != "$value" ) ]]; then
                echo "build_wasm.sh: the images do not agree on $key" >&2
                exit 1
            fi
            value=$one
        done
        echo "$key=$value"
    done
    # Where the dispatch function is in the mix image, the headline's.
    grep -E '^dispatch_(symbol|address|section)=' "$out/mix/image/footprint.txt"
    # A Pico image also names its second boot stage and that stage's hash.
    if [[ "$board" == pico ]]; then
        for key in flash_boot2 flash_boot2_sha256; do
            value=""
            for image in $images; do
                one=$(sed -n "s/^$key=//p" "$out/$image/image/footprint.txt")
                if [[ -z "$one" || ( -n "$value" && "$one" != "$value" ) ]]; then
                    echo "build_wasm.sh: the images do not agree on $key" >&2
                    exit 1
                fi
                value=$one
            done
            echo "$key=$value"
        done
    fi
} > "$out/footprint.txt"

# ----- What a replicator needs, for record_env.sh -----------------------------
{
    echo "runtime=$runtime mode=$mode_name board=$board"
    echo "runtime_source_commit=$got"
    echo "builder=$builder_kind"
    echo "runtime_opt=-O$opt"
    echo "wasi_sdk=$wasi_version"
    echo "wasi_clang=$("$clang" --version | head -1)"
    [[ $runtime == wamr_aot ]] && echo "wamrc=$wamrc_version"
    for wl in $images; do
        echo "module_$wl=$(shasum -a 256 < "$out/$wl/module.wasm" | cut -c1-64) $(wc -c < "$out/$wl/module.wasm" | tr -d ' ')"
        grep -E '^(program_bytes|static_ram_bytes|image_bytes|image_sha256)=' "$out/$wl/image/footprint.txt" \
            | sed "s/^/${wl}_/"
    done
    echo "images_sha256=$(cat "$out/firmware.sha256")"
} > "$out/build.txt"
cat "$out/build.txt"
