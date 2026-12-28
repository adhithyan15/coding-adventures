#!/bin/bash
# Record everything a reader needs to reproduce a run: record_env.sh <run-dir>
#
# Writes <run-dir>/environment.txt: source commit and tree state, every
# toolchain version, the board's identity from its boot chunk, and the
# SHA-256 of every image and module the run flashed.
set -uo pipefail
run=$(cd "$1" && pwd)
tools="${BVM_ESP32_TOOLS:?}"
cli="${BVM_ARDUINO_CLI:-arduino-cli}"
here=$(cd "$(dirname "$0")" && pwd)
bin="$tools/arduino-data/packages/esp32/tools/esp-x32/2610/bin"
{
    echo "## source"
    echo "commit=$(git -C "$here" rev-parse HEAD)"
    echo "fixture_tree=$(git -C "$here" rev-parse HEAD:code/fixtures/board-vm/esp32-bench 2>/dev/null)"
    echo "dirty_files=$(git -C "$here" status --porcelain -- "$here" ../../../packages/rust | wc -l | tr -d ' ')"
    echo
    echo "## host"
    echo "os=$(uname -srm)"
    sw_vers 2>/dev/null | sed 's/^/macos_/; s/:\s*/=/'
    echo "python=$(python3 --version 2>&1)"
    echo "host_cc=$(cc --version | head -1)"
    echo
    echo "## toolchains"
    echo "rustc_host=$(rustc +1.100.0 --version)"
    (. "$tools/export-esp.sh" >/dev/null 2>&1; echo "rustc_xtensa=$(rustc +bvm-esp --version)")
    echo "xtensa_gcc=$("$bin/xtensa-esp32-elf-gcc" --version 2>/dev/null | head -1 || "$bin/xtensa-esp-elf-gcc" --version | head -1)"
    echo "arduino_cli=$("$cli" version 2>&1 | head -1)"
    echo "esp32_core=$(ls "$tools/arduino-data/packages/esp32/hardware/esp32/")"
    esptool=$(ls -d "$tools"/arduino-data/packages/esp32/tools/esptool_py/*/esptool | head -1)
    echo "esptool=$("$esptool" version 2>&1 | tail -1)"
    echo
    echo "## board"
    grep -h "^#BVMBOOT" "$run"/raw/*.txt 2>/dev/null | sed 's/ mode=[a-z]* wl=[^ ]*//; s/ built="[^"]*"//; s/ free_heap=[0-9]* min_free_heap=[0-9]*//' | sort -u
    echo
    echo "## images (sha256, bytes)"
    for d in "$run"/build/*/; do
        name=$(basename "$d")
        [[ -f "$d/bvm_bench.ino.bin" ]] || continue
        echo "$name app=$(shasum -a 256 "$d/bvm_bench.ino.bin" | cut -c1-64) $(wc -c < "$d/bvm_bench.ino.bin" | tr -d ' ')"
        for m in "$d"/emit/*.bvm; do
            [[ -f "$m" ]] && echo "$name module $(basename "$m")=$(shasum -a 256 "$m" | cut -c1-64) $(wc -c < "$m" | tr -d ' ')"
        done
    done
} > "$run/environment.txt"
echo "$run/environment.txt"
