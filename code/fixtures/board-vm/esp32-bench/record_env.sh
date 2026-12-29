#!/bin/bash
# Record everything a reader needs to reproduce a run:
#   record_env.sh <run-dir> [<bvm21-image-dir>]
#
# Writes <run-dir>/environment.txt: source commit and tree state, the
# toolchain versions for the run's board (from meta.json), the board's
# identity from its boot chunks, and the SHA-256 of every image and module
# the run flashed. Toolchains not installed are recorded as "missing", never
# skipped silently.
set -uo pipefail
# No -e: a missing toolchain is recorded as "missing", not fatal. So the
# steps that must work are checked one by one.
run=$(cd "${1:?usage: record_env.sh <run-dir> [<image-dir>]}" && pwd) || exit 1
# BVM21 only: the directory the interpreter's build script wrote the image
# to, whose build records are copied in (see "## interpreter" below).
image_dir=${2:-}
here=$(cd "$(dirname "$0")" && pwd) || exit 1
[[ -f "$run/meta.json" ]] || { echo "$run has no meta.json: not a bench.py run" >&2; exit 1; }
board=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["board"])' "$run/meta.json") || exit 1
# The source section below describes this checkout, so it must be the one
# the run was built from. Recorded later, from a checkout that has moved on,
# it would name the wrong commit and fixture tree: refuse, and say where to
# run it from instead.
run_commit=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["commit"])' "$run/meta.json") || exit 1
head_commit=$(git -C "$here" rev-parse HEAD) || exit 1
if [[ "$run_commit" != "$head_commit" ]]; then
    echo "$run was built from $run_commit but this checkout is at $head_commit;" >&2
    echo "run record_env.sh from a checkout of $run_commit" >&2
    exit 1
fi
cli="${BVM_ARDUINO_CLI:-arduino-cli}"

version() { # <label> <command...>: first line of its version output
    local label=$1
    shift
    local out
    if out=$("$@" 2>&1); then
        echo "$label=$(echo "$out" | head -1)"
    else
        echo "$label=missing"
    fi
}

{
    echo "## source"
    echo "commit=$head_commit"
    echo "fixture_tree=$(git -C "$here" rev-parse "HEAD:$(git -C "$here" rev-parse --show-prefix)" 2>/dev/null)"
    echo "dirty_files=$(git -C "$here" status --porcelain -- "$here" "$here/../../../packages/rust" | wc -l | tr -d ' ')"
    echo
    echo "## host"
    echo "os=$(uname -srm)"
    sw_vers 2>/dev/null | sed 's/^/macos_/; s/:[[:space:]]*/=/'
    version python python3 --version
    version host_cc cc --version
    version rustc_host rustc +1.100.0 --version
    echo
    echo "## toolchains ($board)"
    case "$board" in
    esp32)
        tools="${BVM_ESP32_TOOLS:?}"
        bin="$tools/arduino-data/packages/esp32/tools/esp-x32/2610/bin"
        echo "rustc_xtensa=$(. "$tools/export-esp.sh" >/dev/null 2>&1 && rustc +bvm-esp --version || echo missing)"
        version xtensa_gcc "$bin/xtensa-esp-elf-gcc" --version
        version arduino_cli "$cli" version
        echo "esp32_core=$(ls "$tools/arduino-data/packages/esp32/hardware/esp32/" 2>/dev/null || echo missing)"
        esptool=$(ls -d "$tools"/arduino-data/packages/esp32/tools/esptool_py/*/esptool 2>/dev/null | head -1)
        echo "esptool=$("$esptool" version 2>&1 | tail -1)"
        ;;
    uno_r4 | pico)
        data="${BVM_UNO_R4_ARDUINO:?}"
        version arm_gcc "$data/packages/arduino/tools/arm-none-eabi-gcc/7-2017q4/bin/arm-none-eabi-gcc" --version
        if [[ "$board" == uno_r4 ]]; then
            version arduino_cli "$cli" version
            echo "renesas_core=$(ls "$data/packages/arduino/hardware/renesas_uno/" 2>/dev/null || echo missing)"
            echo "bossac=$(ls "$data/packages/arduino/tools/bossac/" 2>/dev/null || echo missing)"
        else
            version picotool picotool version
            echo "pico_lock_sha256=$(shasum -a 256 "$here/boards/pico/Cargo.lock" | cut -c1-64)"
        fi
        ;;
    esac
    echo "firmware_lock_sha256=$(shasum -a 256 "$here/firmware/Cargo.lock" | cut -c1-64)"
    echo
    # A BVM21 run (its meta.json names an interpreter) was built with that
    # interpreter's own SDK, not only the Arduino core above: record the
    # source it was built from and the SDK, from the same variables its
    # build script reads.
    interp=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1])).get("interpreter", ""))' "$run/meta.json")
    if [[ -n "$interp" ]]; then
        echo "## interpreter ($interp)"
        idf_version() { # <idf-path>: the release ESP-IDF states in version.cmake
            sed -nE 's/^set\(IDF_VERSION_(MAJOR|MINOR|PATCH) ([0-9]+)\)$/\2/p' \
                "$1/tools/cmake/version.cmake" 2>/dev/null | paste -sd. -
        }
        case "$interp" in
        espruino | espruino_o2)
            echo "espruino_commit=$(git -C "${BVM_ESPRUINO_DIR:-/nonexistent}" rev-parse HEAD 2>/dev/null || echo missing)"
            echo "esp_idf=$(idf_version "${IDF_PATH:-/nonexistent}")"
            echo "xtensa_esp32_elf=$(ls "${IDF_TOOLS_PATH:-/nonexistent}/tools/xtensa-esp32-elf/" 2>/dev/null | paste -sd' ' - || echo missing)"
            ;;
        micropython)
            echo "micropython=$(git -C "${BVM_MPY_DIR:-/nonexistent}" describe --tags 2>/dev/null || echo missing)"
            ;;
        esac
        # The image directory, when given, holds the build's own record of
        # its sources and SDKs (build.txt, written by the wasm runtimes'
        # build script) and its size report (size.txt).
        for record in build.txt footprint.txt size.txt; do
            if [[ -n "$image_dir" && -f "$image_dir/$record" ]]; then
                echo "### $record"
                cat "$image_dir/$record"
            fi
        done
        echo
    fi
    # As each board read it back (the boot lines); "missing" if none says.
    echo "## flash"
    for key in flash_hz flash_mode; do
        values=$(grep -h "^#BVMBOOT" "$run"/raw/*.txt 2>/dev/null \
            | LC_ALL=C tr -c '\n -~' '?' \
            | tr ' ' '\n' | sed -n "s/^$key=//p" | sort -u | paste -sd, -)
        echo "$key=${values:-missing}"
    done
    echo
    echo "## board"
    # Boot chunks, minus what changes per build (mode, workload, heap).
    # Board text: anything but printable ASCII becomes "?".
    grep -h "^#BVMBOOT" "$run"/raw/*.txt 2>/dev/null \
        | LC_ALL=C tr -c '\n -~' '?' \
        | sed 's/ mode=[a-z]* wl=[^ ]*//; s/ free_heap=[0-9]*//; s/ min_free_heap=[0-9]*//; s/ module_len=[0-9]*//' \
        | sort -u
    echo
    echo "## images (sha256, bytes)"
    for d in "$run"/build/*/; do
        name=$(basename "$d")
        for image in "$d/bvm_bench.ino.bin" "$d/bvm_bench.bin"; do
            [[ -f "$image" ]] || continue
            echo "$name app=$(shasum -a 256 "$image" | cut -c1-64) $(wc -c < "$image" | tr -d ' ')"
        done
        for m in "$d"/emit/*.bvm; do
            [[ -f "$m" ]] && echo "$name module $(basename "$m")=$(shasum -a 256 "$m" | cut -c1-64) $(wc -c < "$m" | tr -d ' ')"
        done
    done
} > "$run/environment.txt"
echo "$run/environment.txt"
