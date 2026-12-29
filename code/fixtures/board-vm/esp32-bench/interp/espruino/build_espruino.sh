#!/bin/bash
# BVM21: build Espruino 2v29 with the bvmbench library.
#
#   build_espruino.sh <target> <emit-dir> <out-dir>
#
# <target> is
#   esp32   the ESP32 DevKit V1: Espruino's ESP32_IDF4 board with ESP-IDF
#           v4.4.8. (Its other ESP32 board, ESP32, needs the old ESP-IDF
#           v3 toolkit and is not what the 2v29 image for IDF 4 is built
#           from.) Writes <out-dir>/firmware.bin, one image to write at
#           0x1000, and its SHA-256 in <out-dir>/firmware.sha256.
#   linux   the same library in Espruino's Linux build, to test it and the
#           workloads under the real interpreter without a board. Writes
#           <out-dir>/espruino.
#
# <emit-dir> is where `bvm-bench emit` wrote bvm_native.h.
#
# BVM_ESPRUINO_OPT picks the engine (BVM21 reports both, never one for the
# other):
#   stock (default)  the interpreter at Espruino's own flags, -Og; engine
#                    "espruino"
#   O2               the interpreter at -O2 (-Wno-error=array-bounds, which
#                    -O2 alone needs); engine "espruino_o2"
# The board says which in its boot chunk (opt=), and footprint.txt records
# the flags compile_commands.json shows were used.
#
# Inputs, all required (esp32 needs all three, linux only the first):
#   BVM_ESPRUINO_DIR  an Espruino checkout at RELEASE_2V29
#   IDF_PATH          the ESP-IDF v4.4.8 checkout
#   IDF_TOOLS_PATH    its tools
#
# Neither checkout is edited: Espruino is cloned into <out-dir> and built
# there, from clean every time. The library is staged into that clone as
# libs/bvmbench with the bench core beside it, so this build compiles the
# same core/bench_core.c every other build does.
#
# Three settings of the official build are changed:
#   * the CPU clock: Espruino's sdkconfig sets 160 MHz; this sets 240 MHz,
#     the clock BVM20's firmware and the MicroPython build run at;
#   * the bench's own C files are compiled -O2, as MicroPython's build
#     compiles them (the interpreter keeps Espruino's own flags);
#   * the flash bus: Espruino's sdkconfig sets DIO at 40 MHz; this sets QIO
#     at 80 MHz, as Board VM's image runs (measured 2026-12-28: 40 MHz
#     costs Espruino about 1.7 times). The image header stays "dio" at
#     80 MHz: the ROM loads the boot loader in DIO, and the boot loader
#     turns QIO on. (A "qio" header boot-loops this board.)
# and one line of the interpreter, to fix a crash at boot. Stock 2v29 sizes
# its variable store as (free heap - 40,000 bytes) and allocates it as one
# block. With both radios off (the bench's condition, see sweep.py) the free
# heap is larger than its largest block: malloc returns NULL, jsvReset
# memsets address 0 and the board resets in a loop. Measured on the bench's
# ESP32 with the official espruino_2v29_esp32.bin, 2026-12-28: after
# ESP32.enableBLE(false) and ESP32.enableWifi(false), a StoreProhibited
# panic at every boot. The patched line also caps the store at the largest
# free block less 8 KiB. It changes how many variables there are, not how
# any statement runs.
# One more flag only renames: Espruino's asserts keep __FILE__, and its
# sources sit outside the ESP-IDF project directory, so ESP-IDF's own
# path hiding misses them. They are rewritten to /espruino, as build.sh
# does for the Board VM images (see "Images that do not depend on the
# machine" in the bench README), and an image that still holds a local path
# is refused.
set -euo pipefail
# Every build runs with the network denied (BVM21a, nonet.sh): each run of
# this script re-runs itself once through the wrapper, which applies its own
# sandbox (see nonet.sh for BVM_NONET). If it cannot, nothing is built.
nonet="$(cd "$(dirname "$0")" && pwd)/../../nonet.sh"
[[ ${BVM_NONET:-} == "$$" ]] || exec "$nonet" /bin/bash "$0" "$@"
if [[ $# -ne 3 ]]; then
    echo "usage: build_espruino.sh <esp32|linux> <emit-dir> <out-dir>" >&2
    exit 2
fi
target=$1
opt=${BVM_ESPRUINO_OPT:-stock}
case "$opt" in
    stock) engine=espruino opt_name=Og ;;
    O2) engine=espruino_o2 opt_name=O2 ;;
    *) echo "build_espruino.sh: BVM_ESPRUINO_OPT is $opt, not stock or O2" >&2; exit 2 ;;
esac
case "$target" in
    esp32 | linux) ;;
    *) echo "build_espruino.sh: target $target is not esp32 or linux" >&2; exit 2 ;;
esac
src=${BVM_ESPRUINO_DIR:?set BVM_ESPRUINO_DIR to the Espruino RELEASE_2V29 checkout}
if [[ $target == esp32 ]]; then
    : "${IDF_PATH:?set IDF_PATH to ESP-IDF v4.4.8}"
    : "${IDF_TOOLS_PATH:?set IDF_TOOLS_PATH to the tools of ESP-IDF v4.4.8}"
fi
if [[ $target == esp32 ]]; then
    # The ESP-IDF release is part of what a reader must reproduce, so it is
    # checked, not assumed: ESP-IDF states its version in version.cmake, in
    # a git checkout and an unpacked release alike.
    idf_version=$(sed -nE 's/^set\(IDF_VERSION_(MAJOR|MINOR|PATCH) ([0-9]+)\)$/\2/p' \
        "$IDF_PATH/tools/cmake/version.cmake" | paste -sd. -)
    if [[ $idf_version != 4.4.8 ]]; then
        echo "build_espruino.sh: $IDF_PATH is ESP-IDF ${idf_version:-of unknown version}, not v4.4.8" >&2
        exit 1
    fi
fi
commit=6106910b8a3dc1253e3f8388a68d068f4c71fadf # tag RELEASE_2V29
got=$(git -C "$src" rev-parse HEAD)
if [[ $got != "$commit" ]]; then
    echo "build_espruino.sh: $src is at $got, not RELEASE_2V29 ($commit)" >&2
    exit 1
fi
emit=$(cd "$2" && pwd)
[[ -f $emit/bvm_native.h ]] || { echo "build_espruino.sh: no bvm_native.h in $2" >&2; exit 1; }
here=$(cd "$(dirname "$0")" && pwd)
bench=$(cd "$here/../.." && pwd)
mkdir -p "$3"
out=$(cd "$3" && pwd)
# This script deletes and rewrites espruino-src/, firmware.* and espruino
# inside <out-dir>. So it only works in a directory it made itself (marked
# below) or an empty one, as build.sh does: pointed at the wrong directory
# by mistake, it refuses instead of deleting what is there. The listing is
# assigned on its own line so that set -e stops the script if ls fails.
marker="$out/.bvm-espruino-build"
if [[ ! -e "$marker" ]]; then
    contents=$(ls -A "$out")
    if [[ -n "$contents" ]]; then
        echo "$out is not empty and is not a build_espruino.sh output directory; refusing to write there" >&2
        exit 2
    fi
    echo "made by build_espruino.sh; safe for it to rewrite" > "$marker"
fi

tree="$out/espruino-src"
# The checkout this clones from must not be anywhere inside <out-dir>,
# where this build deletes (espruino-src/ and espruino, a natural name for
# a checkout). Walk up from the source, comparing each directory with
# <out-dir> by file identity (-ef), not by spelling: symlinks, `..` and the
# case-insensitive macOS file system cannot make a match look different.
p=$(cd -P "$src" && pwd -P)
while :; do
    if [[ $p -ef $out ]]; then
        echo "build_espruino.sh: BVM_ESPRUINO_DIR is inside $out, where this build deletes" >&2
        exit 2
    fi
    [[ $p == / ]] && break
    p=$(dirname "$p")
done
rm -rf "$tree" "$out/firmware.bin" "$out/firmware.sha256" "$out/espruino" "$out/footprint.txt"
git clone -q --no-hardlinks "$src" "$tree" 2>/dev/null
git -C "$tree" -c advice.detachedHead=false checkout -q "$commit"
lib="$tree/libs/bvmbench"
mkdir -p "$lib"
cp "$here/bvmbench/"*.[ch] "$lib/"
cp "$bench/core/bench_core.c" "$bench/core/bench_core.h" "$bench/core/bench_port.h" \
    "$bench/core/bench_flash.h" "$bench/core/bench_esp32_flash.h" \
    "$bench/core/bench_result.h" "$lib/"
cp "$emit/bvm_native.h" "$lib/"
printf '/* Generated by build_espruino.sh. */\n#define BVM_BENCH_ESPRUINO_OPT "%s"\n' \
    "$opt_name" > "$lib/bench_build.h"
machine=$([[ $target == esp32 ]] && echo esp32 || echo linux)
cat > "$out/bvmbench.make" <<MAKE
# Generated by build_espruino.sh: the bench's sources, added to Espruino's.
SOURCES += libs/bvmbench/bench_core.c libs/bvmbench/bench_port_console.c \\
  libs/bvmbench/bench_port_$machine.c
INCLUDE += -I\$(ROOT)/libs/bvmbench
MAKE

args=(RELEASE=1 SINGLETHREAD=1
    UNSUPPORTEDMAKE="$out/bvmbench.make"
    ESPRUINO_WRAPPERSOURCES=libs/bvmbench/jswrap_bvmbench.c)

if [[ $target == linux ]]; then
    make -C "$tree" BOARD=LINUX PYTHON=python3 "${args[@]}"
    cp "$tree/bin/espruino" "$out/espruino"
    echo "built $out/espruino"
    exit 0
fi

export IDF_TARGET=esp32
# shellcheck disable=SC1091
# export.sh fails when `python` is not the interpreter ESP-IDF's tools were
# installed with (it looks for that version's environment). Sourced here, a
# failure ends this script before it can say anything, so try it in a
# subshell first and show what it printed.
if ! (. "$IDF_PATH/export.sh") >"$out/idf-export.log" 2>&1; then
    tail -20 "$out/idf-export.log" >&2
    echo "ESP-IDF's export.sh failed; is the right python first on PATH?" >&2
    exit 1
fi
. "$IDF_PATH/export.sh" >/dev/null 2>&1
# ESP-IDF 4.4 does not install cmake or ninja on macOS unless asked. Where
# neither PATH nor export.sh has them, use a copy under IDF_TOOLS_PATH (the
# one ESP-IDF 5.5 installs there for the MicroPython build).
for dir in "$IDF_TOOLS_PATH"/tools/cmake/*/CMake.app/Contents/bin \
    "$IDF_TOOLS_PATH"/tools/cmake/*/bin; do
    command -v cmake >/dev/null || [ ! -x "$dir/cmake" ] || PATH="$PATH:$dir"
done
for dir in "$IDF_TOOLS_PATH"/tools/ninja/*; do
    command -v ninja >/dev/null || [ ! -x "$dir/ninja" ] || PATH="$PATH:$dir"
done
command -v cmake >/dev/null || { echo "cmake is not on PATH" >&2; exit 1; }

# 240 MHz, by exact replacement: each line must be there exactly once.
sdkconfig="$tree/targets/esp32/IDF4/sdkconfig"
replace_line() {
    local from=$1 to=$2
    [[ $(grep -cxF -- "$from" "$sdkconfig") == 1 ]] \
        || { echo "build_espruino.sh: sdkconfig has no single line '$from'" >&2; exit 1; }
    awk -v from="$from" -v to="$to" '$0 == from { print to; next } { print }' \
        "$sdkconfig" > "$sdkconfig.new"
    mv "$sdkconfig.new" "$sdkconfig"
}
replace_line "CONFIG_ESP32_DEFAULT_CPU_FREQ_160=y" "# CONFIG_ESP32_DEFAULT_CPU_FREQ_160 is not set"
replace_line "# CONFIG_ESP32_DEFAULT_CPU_FREQ_240 is not set" "CONFIG_ESP32_DEFAULT_CPU_FREQ_240=y"
replace_line "CONFIG_ESP32_DEFAULT_CPU_FREQ_MHZ=160" "CONFIG_ESP32_DEFAULT_CPU_FREQ_MHZ=240"
# The flash bus: QIO at 80 MHz (see the header). Both the current names and
# the old CONFIG_FLASHMODE_* aliases, which would otherwise disagree.
replace_line "# CONFIG_ESPTOOLPY_FLASHMODE_QIO is not set" "CONFIG_ESPTOOLPY_FLASHMODE_QIO=y"
replace_line "CONFIG_ESPTOOLPY_FLASHMODE_DIO=y" "# CONFIG_ESPTOOLPY_FLASHMODE_DIO is not set"
replace_line "# CONFIG_ESPTOOLPY_FLASHFREQ_80M is not set" "CONFIG_ESPTOOLPY_FLASHFREQ_80M=y"
replace_line "CONFIG_ESPTOOLPY_FLASHFREQ_40M=y" "# CONFIG_ESPTOOLPY_FLASHFREQ_40M is not set"
replace_line 'CONFIG_ESPTOOLPY_FLASHFREQ="40m"' 'CONFIG_ESPTOOLPY_FLASHFREQ="80m"'
replace_line "# CONFIG_FLASHMODE_QIO is not set" "CONFIG_FLASHMODE_QIO=y"
replace_line "CONFIG_FLASHMODE_DIO=y" "# CONFIG_FLASHMODE_DIO is not set"

# The variable store, by exact replacement as above (see the header).
main_c="$tree/targets/esp32/main.c"
stock_line='  heapVars = (esp_get_free_heap_size() - 40000) / sizeof(JsVar);  //calculate space for jsVars'
[[ $(grep -cxF -- "$stock_line" "$main_c") == 1 ]] \
    || { echo "build_espruino.sh: main.c has no single stock heapVars line" >&2; exit 1; }
awk -v from="$stock_line" '$0 == from {
    print
    print "  /* BVM21: never more than the largest free block can hold (stock 2v29"
    print "     crashes at boot once both radios are off; see build_espruino.sh). */"
    print "  { int fit = ((int)heap_caps_get_largest_free_block(MALLOC_CAP_8BIT) - 8192) / (int)sizeof(JsVar);"
    print "    if (heapVars > fit) heapVars = fit; }"
    next } { print }' "$main_c" > "$main_c.new"
mv "$main_c.new" "$main_c"
grep -q '^#include "esp_heap_caps.h"' "$main_c" || sed -i.orig '1i\
#include "esp_heap_caps.h"
' "$main_c"
rm -f "$main_c.orig"

args+=(BOARD=ESP32_IDF4 PYTHON=python)
# The component's CMakeLists.txt is generated by make; add the bench files'
# optimisation level to it before building.
mkdir -p "$tree/gen"
make -C "$tree" "${args[@]}" bin/main/CMakeLists.txt
if [[ $opt == O2 ]]; then
    # Espruino's component is compiled -Og; raise exactly that.
    grep -q -- ' -Og ' "$tree/bin/main/CMakeLists.txt" \
        || { echo "build_espruino.sh: no -Og to replace in the component" >&2; exit 1; }
    sed -i.orig 's/ -Og / -O2 -Wno-error=array-bounds /g' "$tree/bin/main/CMakeLists.txt"
    rm -f "$tree/bin/main/CMakeLists.txt.orig"
fi
cat >> "$tree/bin/main/CMakeLists.txt" <<CMAKE

# BVM21: the bench's files, as MicroPython's build compiles them.
set_source_files_properties(
    "$lib/bench_core.c" "$lib/bench_port_console.c"
    "$lib/bench_port_esp32.c" "$lib/jswrap_bvmbench.c"
    PROPERTIES COMPILE_OPTIONS "-O2")

# BVM21: no machine path in the image (asserts print __FILE__). GCC
# applies the last matching map, so the clone's, which lies under \$HOME,
# comes last.
target_compile_options(\${COMPONENT_LIB} PRIVATE
    "-ffile-prefix-map=$HOME=/home" "-ffile-prefix-map=$tree=/espruino")
CMAKE
make -C "$tree" "${args[@]}" bin/espruino_2v29_esp32.bin

build="$tree/bin/build"
grep -qxF "CONFIG_ESP32_DEFAULT_CPU_FREQ_MHZ=240" "$tree/bin/sdkconfig" \
    || { echo "build_espruino.sh: the build did not keep 240 MHz" >&2; exit 1; }
for want in CONFIG_ESPTOOLPY_FLASHFREQ_80M=y CONFIG_ESPTOOLPY_FLASHMODE_QIO=y; do
    grep -qxF "$want" "$tree/bin/sdkconfig" \
        || { echo "build_espruino.sh: the build did not keep $want" >&2; exit 1; }
done
for file in bench_core bench_port_console bench_port_esp32 jswrap_bvmbench; do
    python -I - "$build/compile_commands.json" "$file.c" <<'PY' \
        || { echo "build_espruino.sh: $file.c was not compiled -O2" >&2; exit 1; }
import json, sys
commands = [e["command"].split() for e in json.load(open(sys.argv[1]))
            if e["file"].endswith("/libs/bvmbench/" + sys.argv[2])]
levels = [[a for a in c if a.startswith("-O")] for c in commands]
sys.exit(0 if len(levels) == 1 and levels[0] and levels[0][-1] == "-O2" else 1)
PY
done

# Refuse an image that still holds a machine-specific path: where code and
# read-only data sit in the ESP32's flash-cached address space changes what
# the interpreter costs, so a path's length must not depend on the machine.
for prefix in "$HOME" "$out"; do
    if LC_ALL=C grep -qF -- "$prefix" "$build/espruino.bin"; then
        echo "build_espruino.sh: the image contains the path $prefix; refusing it" >&2
        exit 1
    fi
done

# One image holding the bootloader, the partition table and the application,
# written at 0x1000, as build_mpy.sh makes for MicroPython.
python "$IDF_PATH/components/esptool_py/esptool/esptool.py" --chip esp32 merge_bin \
    --target-offset 0x1000 -o "$out/firmware.bin" \
    --flash_mode dio --flash_freq 80m --flash_size 4MB \
    0x1000 "$build/bootloader/bootloader.bin" \
    0x8000 "$build/partition_table/partition-table.bin" \
    0x10000 "$build/espruino.bin"
# What a sweep and a comparison hold this image to (interp/sweep_common.py).
flags=$(python -I "$bench/interp/opt_flags.py" "$build/compile_commands.json" \
    interpreter=src/jsparse.c bench=libs/bvmbench/bench_core.c idf=driver/gpio.c)
# Where the interpreter's statement loop runs from (placement.py). Espruino
# has no bytecode dispatch loop: it parses the source as it runs, and
# jspeStatement is what every statement of a loop goes through.
placed=$(python -I "$bench/placement.py" xtensa-esp32-elf-objdump \
    "$build/espruino.elf" esp32 '^jspeStatement(\..*)?$')
{
    echo "engine=$engine"
    echo "opt_flags=$flags"
    echo "idf_version=$idf_version"
    echo "flash_hz=80000000"
    echo "flash_mode=qio"
    echo "$placed"
} > "$out/footprint.txt"
python "$IDF_PATH/tools/idf_size.py" "$build/espruino.map" | tee "$out/size.txt"
(cd "$out" && shasum -a 256 firmware.bin | tee firmware.sha256)
echo "built $out/firmware.bin ($(wc -c < "$out/firmware.bin" | tr -d ' ') bytes;" \
    "application $(wc -c < "$build/espruino.bin" | tr -d ' ') bytes)"
