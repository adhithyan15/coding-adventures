#!/bin/bash
# Flash a build.sh output: flash.sh <board> <out-dir> <port>
#
#   esp32   esptool over the CP2102, as arduino-cli upload would
#   uno_r4  arduino-cli upload (bossac through the R4 WiFi's USB bridge)
#   pico    1200-baud touch (or "#B") into the USB bootloader, then picotool;
#           <port> is usb:2e8a:000a. The very first flash of a board running
#           other firmware needs BOOTSEL held while plugging it in.
set -euo pipefail
board=$1 out=$(cd "$2" && pwd) port=$3
case "$board" in
esp32)
    tools=$(cd "${BVM_ESP32_TOOLS:?}" && pwd)
    esptool=$(ls -d "$tools"/arduino-data/packages/esp32/tools/esptool_py/*/esptool | head -1)
    boot_app0=$(ls "$tools"/arduino-data/packages/esp32/hardware/esp32/*/tools/partitions/boot_app0.bin | head -1)
    "$esptool" --chip esp32 --port "$port" --baud 921600 --before default-reset --after hard-reset \
        write-flash -z --flash-mode keep --flash-freq keep --flash-size keep \
        0x1000 "$out/bvm_bench.ino.bootloader.bin" \
        0x8000 "$out/bvm_bench.ino.partitions.bin" \
        0xe000 "$boot_app0" \
        0x10000 "$out/bvm_bench.ino.bin" >&2
    ;;
uno_r4)
    data=$(cd "${BVM_UNO_R4_ARDUINO:?}" && pwd)
    ARDUINO_DIRECTORIES_DATA="$data" ARDUINO_DIRECTORIES_DOWNLOADS="$data/../arduino-downloads" \
        ARDUINO_DIRECTORIES_USER="$data/../arduino-user" \
        "${BVM_ARDUINO_CLI:-arduino-cli}" upload -p "$port" --fqbn arduino:renesas_uno:unor4wifi \
        --input-dir "$out" >&2
    ;;
pico)
    host="${BVM_BENCH_HOST:?}"
    if ! picotool info >/dev/null 2>&1; then
        "$host" touch "$port" >&2 || true
        for _ in $(seq 1 50); do
            picotool info >/dev/null 2>&1 && break
            sleep 0.2
        done
    fi
    picotool info >/dev/null 2>&1 \
        || { echo "Pico is not in BOOTSEL: hold BOOTSEL while plugging it in" >&2; exit 1; }
    picotool load -x -t elf "$out/bvm_bench.elf" >&2
    "$host" resolve "$port" 15 >/dev/null
    ;;
*) echo "bad board $board" >&2; exit 2 ;;
esac
