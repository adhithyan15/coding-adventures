#!/bin/bash
# Build one benchmark image: build.sh <board> <mode> <workload> <out-dir>
#
#   board     esp32 | uno_r4 | pico
#   mode      live-fast | embedded-fast | embedded-stack | ejected-c
#             legacy: live | embedded | native | handwritten | hosted | w0
#   workload  mix | toggle | pulse | edit<N>   ("any" for live: one live
#             image serves every workload). sensor_loop is a separate I2C run.
#
# Environment:
#   BVM_ESP32_TOOLS        espup Xtensa toolchain + Arduino ESP32 core
#                          (export-esp.sh, arduino-data)           [esp32]
#   BVM_UNO_R4_ARDUINO     Arduino data directory with the Renesas core
#                          and its Arm GCC                         [uno_r4, pico]
#   BVM_ARDUINO_CLI        arduino-cli binary (default arduino-cli) [esp32, uno_r4]
#   BVM_BENCH_HOST         the bvm-bench host binary
#   BVM_BENCH_RECORDER       none (deployment default), full, or digest (live only)
#   BVM_BENCH_EXTRA_FEATURES legacy feature flags
#   BVM_BENCH_LIVE_TRACE_MAX   optional live recorder limit (default 528)
#   BVM_BENCH_ESP32_GPIO      "owned" selects the common preclaimed GPIO port
#                          embedded-fast for an ESP32/Pico embedded image;
#                          extra firmware features for live or W0
#   BVM_BENCH_HOSTED_DIR   hosted only: C sources that run the workload
#                          (BVM21: a WebAssembly runtime and its module)
#   BVM_BENCH_HOSTED_MODE  hosted only: the mode name its chunks report
#   BVM_BENCH_DISPATCH     hosted only: a regular expression naming the
#                          engine's dispatch function, whose placement
#                          footprint.txt records (placement.py)
#
# "hosted" is how BVM21 measures a runtime that runs a compiled-in program
# (a WebAssembly interpreter, say) with this bench's own port and core, so
# that every effect is timed by exactly the code BVM20's builds use. The
# core treats it as a native build: each trial calls bench_workload(),
# which BVM_BENCH_HOSTED_DIR's bench_workload.c defines. Everything in that
# directory is staged beside the core. Its top-level hosted_*.c files are
# the runtime's own sources: the Arduino boards compile them as sketch
# files; the Pico's build.rs compiles them without the bench's -Werror and
# links the toolchain's C library for them (boards/pico/build.rs). A
# runtime whose sources include their headers by bare name from several
# directories lists those directories, relative to the hosted directory, one
# per line in hosted_include_dirs.txt; the Arduino boards add each as -I.
# (The Pico's build.rs does not read it, so a Pico build refuses it.)
#
# Every board compiles the same core/ sources, the same generated module and
# ejected C, and its own port layer (boards/<board>/). Writes the image, the
# exact sources compiled in, and footprint.txt to <out-dir>.
#
# footprint.txt also records what the image was configured for, which the
# analysis holds against what the board reads back and against every other
# image it is compared with:
#   flash_hz, flash_mode  esp32: from the Arduino core's sdkconfig for this
#                         FQBN (80 MHz QIO, pinned below); pico: the second
#                         stage boot loader's (W25Q080, quad; rp2040-boot2
#                         builds it with CLKDIV 2, so 62.5 MHz); uno_r4: "n/a" (internal flash)
#   opt_flags, idf_version
set -euo pipefail
# Every build runs with the network denied (BVM21a, nonet.sh): each run of
# this script re-runs itself once through the wrapper, which applies its own
# sandbox (see nonet.sh for BVM_NONET). If it cannot, nothing is built.
nonet="$(cd "$(dirname "$0")" && pwd)/nonet.sh"
[[ ${BVM_NONET:-} == "$$" ]] || exec "$nonet" /bin/bash "$0" "$@"

board=$1 mode=$2 workload=$3 out=$4
here=$(cd "$(dirname "$0")" && pwd)
case "$board" in esp32 | uno_r4 | pico) ;; *) echo "bad board $board" >&2; exit 2 ;; esac
deployment=legacy
extra=${BVM_BENCH_EXTRA_FEATURES:-}
case "$mode" in
    live-fast | embedded-fast | embedded-stack | ejected-c)
        [[ -z "$extra" ]] || { echo "deployment selects its own features" >&2; exit 2; }
        deployment=$mode
        case "$mode" in
            live-fast)
                mode=live
                extra=live-fast
                if [[ "$board" == uno_r4 ]]; then extra=live-fast,small-endpoint; fi
                ;;
            embedded-fast) mode=embedded; extra=embedded-fast ;;
            embedded-stack) mode=embedded ;;
            ejected-c) mode=native ;;
        esac
        ;;
esac
case "$mode" in live | embedded | native | handwritten | w0 | hosted) ;; *) echo "bad mode $mode" >&2; exit 2 ;; esac
# Record any opt-in in the footprint and boot line. An unset option keeps
# the original image. Reject a variable left exported for another mode.
embedded_fast=0
sensor=0
if [[ "$workload" == sensor_loop ]]; then
    case "$mode" in
    embedded | handwritten | hosted) sensor=1 ;;
    *) echo "sensor_loop requires embedded, handwritten, or hosted mode" >&2; exit 2 ;;
    esac
fi
if [[ -n "$extra" ]]; then
    case "$mode" in
    live | w0) ;;
    embedded)
        if [[ "$extra" != embedded-fast ]]; then
            echo "embedded builds accept only BVM_BENCH_EXTRA_FEATURES=embedded-fast; unset it for the stack image" >&2
            exit 2
        fi
        if [[ "$board" == uno_r4 && "$deployment" == legacy ]]; then
            echo "use the guarded embedded-fast deployment on Uno R4" >&2
            exit 2
        fi
        embedded_fast=1
        ;;
    *)
        echo "BVM_BENCH_EXTRA_FEATURES is set ($extra) but does not apply to $mode: unset it" >&2
        exit 2
        ;;
    esac
    # Feature names only: the value goes into a C string and a cargo argument.
    if [[ ! "$extra" =~ ^[a-z0-9-]+(,[a-z0-9-]+)*$ ]]; then
        echo "BVM_BENCH_EXTRA_FEATURES must be a comma-separated list of feature names" >&2
        exit 2
    fi
    if [[ "$embedded_fast" == 0 && ",$extra," == *,embedded-fast,* ]]; then
        echo "embedded-fast applies only to embedded images" >&2
        exit 2
    fi
    extra=$(tr ',' '\n' <<<"$extra" | sort -u | paste -sd, -)
fi
extra_features=${extra:-none}
owned_gpio=0
if [[ "$deployment" != legacy && "$board" == esp32 && "$sensor" == 0 ]]; then owned_gpio=1; fi
if [[ -n "${BVM_BENCH_ESP32_GPIO:-}" ]]; then
    if [[ "$board" != esp32 || "$BVM_BENCH_ESP32_GPIO" != owned || "$sensor" == 1 ]]; then
        echo "BVM_BENCH_ESP32_GPIO=owned applies only to ESP32 GPIO workloads" >&2
        exit 2
    fi
    owned_gpio=1
fi
live_fast=0
trace_max=528
recorder=${BVM_BENCH_RECORDER:-full}
if [[ "$deployment" != legacy ]]; then recorder=${BVM_BENCH_RECORDER:-none}; fi
case "$recorder" in
    none | full) ;;
    digest) [[ "$mode" == live ]] || { echo "digest recording applies to live images" >&2; exit 2; } ;;
    *) echo "recorder must be none, full or digest" >&2; exit 2 ;;
esac
if [[ ",$extra," == *,live-fast,* ]]; then
    if [[ "$mode" != live ]]; then
        echo "live-fast applies only to live images" >&2
        exit 2
    fi
    live_fast=1
fi
if [[ "$deployment" == live-fast && "$board" == uno_r4 && "$recorder" == full ]]; then
    trace_max=80
fi
if [[ -n "${BVM_BENCH_LIVE_TRACE_MAX:-}" ]]; then
    if [[ "$mode" != live || "$recorder" != full || ! "$BVM_BENCH_LIVE_TRACE_MAX" =~ ^[1-9][0-9]{0,2}$ ]] ||
       (( BVM_BENCH_LIVE_TRACE_MAX < 16 || BVM_BENCH_LIVE_TRACE_MAX > 528 )); then
        echo "BVM_BENCH_LIVE_TRACE_MAX must be 16..528 for a live-only build" >&2
        exit 2
    fi
    trace_max=$BVM_BENCH_LIVE_TRACE_MAX
fi
if [[ "$recorder" != full ]]; then trace_max=0; fi
recorder_bytes=$((trace_max * 12))
if [[ "$recorder" == digest ]]; then recorder_bytes=12; fi
uno_live_guard=0
uno_guard_stack=0
if [[ "$board" == uno_r4 && "$live_fast" == 1 ]]; then
    if [[ "$deployment" == legacy ]] && (( trace_max > 80 )); then
        echo "Uno R4 live-fast requires an explicit edit recorder limit of 80 events or fewer" >&2
        exit 2
    fi
    uno_live_guard=1
    uno_guard_stack=4096
    if [[ "$deployment" != legacy ]]; then uno_guard_stack=2560; fi
elif [[ "$board" == uno_r4 && "$embedded_fast" == 1 ]]; then
    uno_live_guard=1
    uno_guard_stack=2048
fi
host="${BVM_BENCH_HOST:?build the host tool and set BVM_BENCH_HOST}"
cli="${BVM_ARDUINO_CLI:-arduino-cli}"
# The mode the core is compiled as (core_mode) and the name the image's
# chunks report (mode_name) differ for two kinds of build:
#   hosted  a runtime's bench_workload() stands where a native build's C
#           does, and names itself (BVM_BENCH_HOSTED_MODE);
#   w0      BVM27 W0: the live image plus the on-board measurement commands
#           of core/bench_w0.c, reporting "w0" so it is never taken for a
#           live image.
mode_name=$mode core_mode=$mode
w0=0
if [[ "$mode" == w0 ]]; then
    core_mode=live
    w0=1
fi
if [[ "$mode" == hosted ]]; then
    hosted_dir=$(cd "${BVM_BENCH_HOSTED_DIR:?hosted builds need BVM_BENCH_HOSTED_DIR}" && pwd)
    mode_name=${BVM_BENCH_HOSTED_MODE:?hosted builds need BVM_BENCH_HOSTED_MODE}
    # The name goes into C string literals and the host's parsers: keep it
    # to what every one of them reads the same way.
    if [[ ! "$mode_name" =~ ^[a-z][a-z0-9_]{0,22}$ ]]; then
        echo "BVM_BENCH_HOSTED_MODE must match [a-z][a-z0-9_]{0,22}" >&2
        exit 2
    fi
    case "$mode_name" in live | embedded | native | handwritten | w0)
        echo "BVM_BENCH_HOSTED_MODE $mode_name is a BVM20 mode" >&2; exit 2 ;;
    esac
    [[ -f "$hosted_dir/bench_workload.c" ]] || { echo "$hosted_dir has no bench_workload.c" >&2; exit 2; }
    dispatch=${BVM_BENCH_DISPATCH:?hosted builds need BVM_BENCH_DISPATCH}
    core_mode=native # to the core, a hosted runtime is a C function per trial
fi
case "$board" in esp32) baud=921600 ;; *) baud=115200 ;; esac
mkdir -p "$out"
out=$(cd "$out" && pwd)
# This script deletes and rewrites emit/ and src/ inside <out-dir>. So it
# only works in a directory it made itself (marked below) or an empty one:
# pointed at a source tree by mistake, it refuses instead of deleting src/.
marker="$out/.bvm-bench-build"
if [[ ! -e "$marker" ]]; then
    # Assigned on its own line so that set -e stops the script when ls
    # fails (an unreadable directory): inside [[ ]] a failed substitution
    # is just empty, and the directory would pass as empty.
    contents=$(ls -A "$out")
    if [[ -n "$contents" ]]; then
        echo "$out is not empty and is not a build.sh output directory; refusing to write there" >&2
        exit 2
    fi
    echo "made by build.sh; safe for it to rewrite" > "$marker"
fi

# 1. Module, ejected C and header, generated from the workload definition.
emit="$out/emit"
rm -rf "$emit"
if [[ "$core_mode" == live ]]; then
    "$host" emit "$emit" mix >/dev/null # only the header is used
else
    "$host" emit "$emit" "$workload" >/dev/null
fi

# 2. Stage the sources this build compiles.
# Not "sketch": arduino-cli owns <build-path>/sketch and clears it.
stage="$out/src/bvm_bench"
rm -rf "$out/src"
mkdir -p "$stage"
cp "$here/core/"*.{c,h} "$emit/bvm_native.h" "$stage/"
hosted_includes=""
if [[ "$mode" == hosted ]]; then
    cp -R "$hosted_dir/." "$stage/"
    if [[ -f "$stage/hosted_include_dirs.txt" ]]; then
        [[ "$board" != pico ]] || { echo "the Pico build does not read hosted_include_dirs.txt" >&2; exit 2; }
        while IFS= read -r dir; do
            # Relative, inside the stage, and free of anything a shell or a
            # compiler flag would read differently.
            if [[ ! "$dir" =~ ^[A-Za-z0-9_][A-Za-z0-9_./-]*$ || "$dir" == *..* || ! -d "$stage/$dir" ]]; then
                echo "hosted_include_dirs.txt: '$dir' is not a directory inside the hosted sources" >&2
                exit 2
            fi
            hosted_includes="$hosted_includes -I$stage/$dir"
        done < "$stage/hosted_include_dirs.txt"
    fi
fi
if [[ "$board" != pico ]]; then
    cp "$here/boards/$board/bvm_bench/"*.{ino,cpp} "$stage/"
fi
upper=$(echo "$core_mode" | tr a-z A-Z)
cat > "$stage/bench_config.h" <<CFG
/* Generated by build.sh. */
#ifndef BENCH_CONFIG_H
#define BENCH_CONFIG_H
#define BVM_MODE_LIVE 1
#define BVM_MODE_EMBEDDED 2
#define BVM_MODE_NATIVE 3
#define BVM_MODE_HANDWRITTEN 4
#define BVM_BENCH_MODE BVM_MODE_$upper
#define BVM_BENCH_MODE_NAME "$mode_name"
#define BVM_BENCH_WORKLOAD "$workload"
#define BENCH_BOARD "$board"
#define BENCH_BAUD $baud
#define BVM_BENCH_EXTRA_FEATURES_NAME "$extra_features"
$([[ "$mode" == hosted ]] && echo '#define BVM_BENCH_HOSTED 1')
$([[ "$w0" == 1 ]] && echo '#define BVM_BENCH_W0 1')
$([[ "$embedded_fast" == 1 ]] && echo '#define BVM_BENCH_EMBEDDED_FAST 1')
$([[ "$sensor" == 1 ]] && echo '#define BVM_BENCH_SENSOR 1')
$([[ "$sensor" == 1 && "$board" == pico ]] && echo '#define BVM_BENCH_SENSOR_PICO 1')
$([[ "$live_fast" == 1 ]] && echo '#define BVM_BENCH_LIVE_FAST 1')
$([[ "$uno_live_guard" == 1 ]] && echo '#define BVM_BENCH_UNO_LIVE_GUARD 1')
$([[ "$uno_live_guard" == 1 ]] && echo "#define BVM_BENCH_UNO_STACK_BYTES ${uno_guard_stack}u")
$([[ "$owned_gpio" == 1 ]] && echo '#define BVM_BENCH_ESP32_OWNED_GPIO 1')
$([[ "$recorder" == none ]] && echo '#define BVM_BENCH_NO_RECORDER 1')
$([[ "$recorder" == digest ]] && echo '#define BVM_BENCH_DIGEST_RECORDER 1')
$([[ "$trace_max" != 528 ]] && echo "#define BENCH_TRACE_MAX ${trace_max}u")
#endif
CFG
if [[ "$w0" == 1 ]]; then
    cp "$here/core/bench_w0.c" "$stage/"
else
    rm -f "$stage/bench_w0.c"
fi
case "$mode" in
    native) cp "$emit/$workload.c" "$stage/bench_workload.c" ;;
    handwritten) cp "$here/handwritten/$workload.c" "$stage/bench_workload.c" ;;
esac
firmware_features="$core_mode"
if [[ "$w0" == 1 ]]; then firmware_features="live,w0"; fi
firmware_features="$firmware_features${extra:+,$extra}"
if [[ "$sensor" == 1 ]]; then firmware_features="$firmware_features,sensor"; fi
if [[ "$mode" == embedded ]]; then
    export BVM_BENCH_EMBEDDED_MODULE="$emit/$workload.bvm"
fi

target="${BVM_BENCH_TARGET_DIR:-$out/../target-$board}"
mkdir -p "$target"
target=$(cd "$target" && pwd)

# The image must not depend on where things sit on this machine. Rust keeps
# source paths in panic-location strings, Arduino cores keep the sketch and
# core paths, and those strings live in flash next to the interpreter's
# dispatch tables. Measured on the ESP32 (2026-12-28): the same code built
# from a checkout path 57 characters shorter moved the read-only data by 160
# bytes and changed the live VM's cost per GPIO write by up to 40% (mix 3,946
# vs 2,821 cycles), through the flash cache. So every machine-specific prefix
# is rewritten to a fixed one, and step 4 refuses an image that still holds
# one. (Paths also name the user; a published image must not.)
repo=$(cd "$here/../../../.." && pwd)
remap="--remap-path-prefix=$HOME=/home --remap-path-prefix=$repo=/bvm"
for toolchain in 1.100.0 bvm-esp; do
    sysroot=$(rustc "+$toolchain" --print sysroot 2>/dev/null) &&
        remap="$remap --remap-path-prefix=$sysroot=/rustc/$toolchain"
done
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }$remap"
# __DATE__ and __TIME__ (the ESP32 core prints its compile time) follow the
# commit, not the clock, so two builds of one commit are byte-identical.
if [[ -z "${SOURCE_DATE_EPOCH:-}" ]]; then
    SOURCE_DATE_EPOCH=$(git -C "$repo" log -1 --format=%ct 2>/dev/null) || SOURCE_DATE_EPOCH=0
fi
export SOURCE_DATE_EPOCH

# Keep a Rust static library's weak C-library helpers private, so the board
# SDK's own libc is the one linked (the ESP32 needs its cache-safe copies).
privatize() { # <nm> <objcopy> <archive> <out-archive>
    "$1" --defined-only "$3" \
        | awk '$2 == "W" && $3 ~ /^[a-z][a-zA-Z0-9_]*$/ {print $3, "bvm_internal_" $3}' \
        | sort -u > "$out/private-symbols.txt"
    "$2" --redefine-syms="$out/private-symbols.txt" "$3" "$4"
}

arduino_compile() { # <data-dir> <fqbn> <ldflags> [<c/c++ extra flags>]
    ARDUINO_DIRECTORIES_DATA="$1" ARDUINO_DIRECTORIES_DOWNLOADS="$1/../arduino-downloads" \
        ARDUINO_DIRECTORIES_USER="$1/../arduino-user" \
        "$cli" compile --fqbn "$2" --build-path "$out" \
        --build-property "compiler.libraries.ldflags=$3" \
        --build-property "compiler.c.extra_flags=${4:-}" \
        --build-property "compiler.cpp.extra_flags=${4:-}" "$stage" > "$out/compile.log"
}

case "$board" in
esp32)
    tools=$(cd "${BVM_ESP32_TOOLS:?}" && pwd)
    bin="$tools/arduino-data/packages/esp32/tools/esp-x32/2610/bin"
    ldflags=""
    if [[ "$core_mode" == live || "$mode" == embedded ]]; then
        (. "$tools/export-esp.sh" && CARGO_TARGET_DIR="$target" cargo +bvm-esp build --locked \
            --offline --manifest-path "$here/firmware/Cargo.toml" -Z build-std=core \
            --target xtensa-esp32-none-elf --release --features "$firmware_features,board-esp32" >&2)
        privatize "$bin/xtensa-esp-elf-nm" "$bin/xtensa-esp-elf-objcopy" \
            "$target/xtensa-esp32-none-elf/release/libboard_vm_esp32_bench_firmware.a" \
            "$out/libbvm_bench_private.a"
        if [[ "$embedded_fast" == 1 && "$owned_gpio" == 1 ]]; then
            python3 "$here/place_esp32_fast.py" "$bin/xtensa-esp-elf" "$out/libbvm_bench_private.a"
        fi
        ldflags="$out/libbvm_bench_private.a"
    fi
    # GCC 14: rewrite the tools, sketch, build and home prefixes.
    arduino_compile "$tools/arduino-data" \
        "esp32:esp32:esp32:FlashSize=4M,PartitionScheme=default,CPUFreq=240,FlashFreq=80,FlashMode=qio" "$ldflags" \
        "-ffile-prefix-map=$tools=/esp32-tools -ffile-prefix-map=$out=/build -ffile-prefix-map=$HOME=/home$hosted_includes"
    elf="$out/bvm_bench.ino.elf" image="$out/bvm_bench.ino.bin" size="$bin/xtensa-esp-elf-size"
    nm="$bin/xtensa-esp-elf-nm" objdump="$bin/xtensa-esp-elf-objdump"
    ;;
uno_r4)
    data=$(cd "${BVM_UNO_R4_ARDUINO:?}" && pwd)
    bin="$data/packages/arduino/tools/arm-none-eabi-gcc/7-2017q4/bin"
    ldflags=""
    if [[ "$core_mode" == live || "$mode" == embedded ]]; then
        CARGO_TARGET_DIR="$target" cargo +1.100.0 build --locked --offline \
            --manifest-path "$here/firmware/Cargo.toml" --target thumbv7em-none-eabihf \
            --release --features "$firmware_features,board-uno-r4" >&2
        privatize "$bin/arm-none-eabi-nm" "$bin/arm-none-eabi-objcopy" \
            "$target/thumbv7em-none-eabihf/release/libboard_vm_esp32_bench_firmware.a" \
            "$out/libbvm_bench_private.a"
        ldflags="$out/libbvm_bench_private.a"
    fi
    # GCC 7.2 has no -ffile-prefix-map. The one path this core puts in the
    # image is its -DPROJECT_NAME="<build path>/<sketch>", which arduino_main
    # keeps; the core's recipe applies these flags after it, so redefine it.
    if [[ "$uno_live_guard" == 1 ]]; then ldflags="$ldflags -Wl,--wrap=_sbrk"; fi
    arduino_compile "$data" "arduino:renesas_uno:unor4wifi" "$ldflags" \
        '-UPROJECT_NAME "-DPROJECT_NAME=\"/build/bvm_bench\""'"$hosted_includes"
    elf="$out/bvm_bench.ino.elf" image="$out/bvm_bench.ino.bin" size="$bin/arm-none-eabi-size"
    nm="$bin/arm-none-eabi-nm" objdump="$bin/arm-none-eabi-objdump"
    ;;
pico)
    data=$(cd "${BVM_UNO_R4_ARDUINO:?}" && pwd)
    bin="$data/packages/arduino/tools/arm-none-eabi-gcc/7-2017q4/bin"
    features="$core_mode"
    if [[ "$w0" == 1 ]]; then features="w0"; fi
    features="$features${extra:+,$extra}"
    if [[ "$sensor" == 1 ]]; then features="$features,sensor"; fi
    BVM_BENCH_STAGE="$stage" BVM_ARM_GCC_BIN="$bin" CARGO_TARGET_DIR="$target" \
        cargo +1.100.0 build --locked --offline --manifest-path "$here/boards/pico/Cargo.toml" \
        --target thumbv6m-none-eabi --release --features "$features" >&2
    elf="$out/bvm_bench.elf" image="$out/bvm_bench.bin"
    cp "$target/thumbv6m-none-eabi/release/bvm-bench-pico" "$elf"
    "$bin/arm-none-eabi-objcopy" -O binary "$elf" "$image"
    size="$bin/arm-none-eabi-size" nm="$bin/arm-none-eabi-nm"
    objdump="$bin/arm-none-eabi-objdump"
    ;;
esac

# Refuse an image that still holds a machine-specific path (see the remaps
# above): its layout, and so its measurements, would depend on this machine.
for prefix in "$HOME" "$repo" "$out"; do
    if LC_ALL=C grep -qF -- "$prefix" "$image"; then
        echo "$image contains the path $prefix; refusing a machine-dependent image" >&2
        exit 1
    fi
done

# 3. Footprint. program_bytes and static_ram_bytes are what each board's own
#    toolchain reports, so a mode's numbers compare within a board:
#    - Arduino boards (esp32, uno_r4): the core's "Sketch uses" and "Global
#      variables" lines. Berkeley data+bss is not RAM on the ESP32, whose
#      "data" includes read-only data mapped from flash.
#    - pico: the sections' sizes by address (`size -A`): RAM is every
#      section placed at 0x20000000 or above (.data, .bss, .uninit); flash is
#      every section at 0x10000000..0x20000000 plus .data's load image, which
#      is copied from flash at boot. Berkeley totals are not used: once .data
#      holds code (the runtime's `hot-path-in-ram` loop), `size -B` counts it
#      as text, and the RAM it occupies would go unreported.
#    Berkeley text/data/bss is recorded for every board as well.
{
    echo "board=$board mode=$mode_name workload=$workload"
    echo "extra_features=$extra_features"
    echo "deployment=$deployment recorder=$recorder recorder_bytes=$recorder_bytes"
    echo "trace_max=$trace_max trace_bytes=$((trace_max * 12))"
    if [[ "$uno_live_guard" == 1 ]]; then echo "guarded_stack_bytes=$uno_guard_stack"; fi
    if [[ "$board" == esp32 ]]; then
        if [[ "$owned_gpio" == 1 ]]; then echo "gpio_port=owned"; else echo "gpio_port=arduino"; fi
    fi
    echo "engine=bvm20-$mode_name"
    rust_flags=""
    if [[ "$core_mode" == live || "$mode" == embedded ]]; then rust_flags=",rust:opt-level=${CARGO_PROFILE_RELEASE_OPT_LEVEL:-s}+lto"; fi
    echo "opt_flags=c:-Os$rust_flags"
    case "$board" in
    esp32)
        # The core's sdkconfig for the FQBN above, copied into the build.
        # Each line is looked for on its own: a build that has none records
        # nothing, and a run of it is refused (no flash_hz).
        if grep -qx 'CONFIG_ESPTOOLPY_FLASHFREQ_80M=y' "$out/sdkconfig"; then echo "flash_hz=80000000"; fi
        if grep -qx 'CONFIG_ESPTOOLPY_FLASHFREQ_40M=y' "$out/sdkconfig"; then echo "flash_hz=40000000"; fi
        if grep -qx 'CONFIG_ESPTOOLPY_FLASHMODE_QIO=y' "$out/sdkconfig"; then echo "flash_mode=qio"; fi
        if grep -qx 'CONFIG_ESPTOOLPY_FLASHMODE_DIO=y' "$out/sdkconfig"; then echo "flash_mode=dio"; fi
        sed -nE 's/^# Espressif IoT Development Framework \(ESP-IDF\) ([0-9.]+) .*/idf_version=\1/p' "$out/sdkconfig"
        ;;
    pico)
        echo "flash_hz=62500000"
        echo "flash_mode=quad"
        # The XIP divider and the second stage that sets it: the one named in
        # the firmware's source. The rp2040-boot2 crate compiles its stages
        # with PICO_FLASH_SPI_CLKDIV=2, the value pico-sdk's board header for
        # the Pico also uses; the boot line reads clock and width back.
        echo "flash_clkdiv=2"
        boot2=$(sed -nE 's/.*rp2040_boot2::BOOT_LOADER_([A-Z0-9_]+);.*/\1/p' \
            "$here/boards/pico/src/main.rs" | tr '[:upper:]' '[:lower:]')
        [[ "$boot2" == w25q080 ]] || { echo "unexpected boot2: $boot2" >&2; exit 1; }
        echo "flash_boot2=$boot2"
        # The stage as built: the image's first 256 bytes, so that two images
        # can be held to the same one, whoever compiled it.
        # Assigned first: a failure inside echo's own $(...) would be lost.
        # An empty image hashes to 64 digits too, so the stage's size is checked.
        [[ $(head -c 256 "$out/bvm_bench.bin" | wc -c) -eq 256 ]] \
            || { echo "no boot2 stage in $out/bvm_bench.bin" >&2; exit 1; }
        boot2_sha=$(head -c 256 "$out/bvm_bench.bin" | shasum -a 256 | cut -d' ' -f1)
        [[ "$boot2_sha" =~ ^[0-9a-f]{64}$ ]] \
            || { echo "could not hash the boot2 stage" >&2; exit 1; }
        echo "flash_boot2_sha256=$boot2_sha"
        echo "idf_version=none"
        ;;
    uno_r4)
        echo "flash_hz=n/a"
        echo "flash_mode=n/a"
        echo "idf_version=none"
        ;;
    esac
    berkeley=$("$size" -B "$elf" | awk 'NR == 2 {print $1, $2, $3}')
    read -r text data bss <<<"$berkeley"
    echo "text=$text data=$data bss=$bss"
    if [[ -f "$out/compile.log" ]] && grep -q "Global variables" "$out/compile.log"; then
        grep -E "Sketch uses|Global variables" "$out/compile.log"
        awk '/Sketch uses/ {print "program_bytes=" $3} /Global variables use/ {print "static_ram_bytes=" $4}' \
            "$out/compile.log"
    else
        read -r flash ram <<<"$("$size" -A "$elf" | awk '
            $3 >= 268435456 && $3 < 536870912 { flash += $2 }
            $3 >= 536870912 && $3 < 553648128 { ram += $2 }
            $1 == ".data" { flash += $2 }
            END { print flash + 0, ram + 0 }')"
        echo "program_bytes=$flash"
        echo "static_ram_bytes=$ram"
    fi
    fn=$("$nm" -S "$elf" | awk '$4 == "bench_workload" {print $2}')
    if [[ -n "$fn" ]]; then echo "workload_function_bytes=$((16#$fn))"; fi
    # The interpreter's dispatch loop, in the live and embedded images. Its
    # size is a tripwire: a source change that looks harmless can change
    # the loop's machine code (a clippy-suggested `mem::take` once grew it
    # by 183 bytes and cost 156 cycles per GPIO write on the ESP32), and a
    # run whose loop size differs from the profiled build's is a run of
    # different code. Absent from native and hand-written images.
    # awk reads all of nm's output (no early `exit`): closing the pipe early
    # kills nm with SIGPIPE, which pipefail turns into a failed build.
    loop=$("$nm" -S "$elf" | awk '$4 ~ /run_code_slice_with_const_pool/ && !seen++ {print $2}')
    if [[ -n "$loop" ]]; then echo "interpreter_loop_bytes=$((16#$loop))"; fi
    # Where the dispatch loop runs from (placement.py): the engine's in a
    # hosted image, Board VM's in a live or embedded one. A native or
    # hand-written image has no loop. A failure here is a failed build.
    if [[ "$mode" == hosted ]]; then
        python3 -I "$here/placement.py" "$objdump" "$elf" "$board" "$dispatch"
    elif [[ "$deployment" == embedded-stack && -z "$loop" ]]; then
        echo "dispatch_inlined=1"
        python3 -I "$here/placement.py" "$objdump" "$elf" "$board" '^bench_embedded_run$'
    elif [[ "$core_mode" == live || "$mode" == embedded ]]; then
        python3 -I "$here/placement.py" "$objdump" "$elf" "$board" \
            run_code_slice_with_const_pool
    else
        printf 'dispatch_symbol=none\ndispatch_region=none\n'
    fi
    if [[ "$embedded_fast" == 1 || "$live_fast" == 1 ]]; then
        fast_placement=$(python3 -I "$here/placement.py" "$objdump" "$elf" "$board" execute_fast)
        case "$board" in esp32) fast_region=iram ;; pico) fast_region=ram ;; uno_r4) fast_region=flash ;; esac
        if ! grep -qx "dispatch_region=$fast_region" <<<"$fast_placement"; then
            echo "embedded fast loop does not run entirely from $fast_region" >&2
            exit 1
        fi
        sed 's/^dispatch_/fast_dispatch_/' <<<"$fast_placement"
    fi
    if [[ "$mode" == embedded ]]; then
        python3 - "$emit/$workload.bvm" "$image" <<'PY'
from hashlib import sha256
from pathlib import Path
from sys import argv
module, image = (Path(p).read_bytes() for p in argv[1:])
assert image.count(module) == 1, "expected one exact copy of the module in the image"
print(f"module_bytes={len(module)} module_sha256={sha256(module).hexdigest()}")
PY
    fi
    echo "image_bytes=$(wc -c < "$image" | tr -d ' ')"
    echo "image_sha256=$(shasum -a 256 "$image" | cut -c1-64)"
} > "$out/footprint.txt"
echo "$image"
