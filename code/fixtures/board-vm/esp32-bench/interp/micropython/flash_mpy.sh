#!/bin/bash
# BVM21: flash a build_mpy.sh output: flash_mpy.sh <board> <out-dir> <port>
#
#   esp32   erase, then esptool writes firmware.bin at 0x1000; <port> is the
#           CP2102's serial port. $BVM_ESP32_TOOLS as for flash.sh.
#   pico    1200-baud touch into the USB bootloader, then picotool loads
#           firmware.uf2; <port> is the running firmware's (usb:2e8a:000a
#           for BVM20, usb:2e8a:0005 for MicroPython). Both take the touch.
#   uno_r4  bootloader entry over SWD (boards/uno_r4/swd.sh), then bossac
#           writes firmware.bin, which build_mpy.sh linked at 0x4000, after
#           the Arduino bootloader; <port> is usb:2341:1002, the bridge.
#           $BVM_UNO_R4_ARDUINO as for flash.sh.
#
# The image's SHA-256 is checked against <out-dir>/firmware.sha256 first.
# $BVM_BENCH_HOST is the bvm-bench binary.
set -euo pipefail
board=$1 out=$(cd "$2" && pwd) port=$3
here=$(cd "$(dirname "$0")" && pwd)
bench=$(cd "$here/../.." && pwd)
host="${BVM_BENCH_HOST:?}"
(cd "$out" && shasum -a 256 -c firmware.sha256 >&2)
case "$board" in
esp32)
    tools=$(cd "${BVM_ESP32_TOOLS:?}" && pwd)
    esptool=$(ls -d "$tools"/arduino-data/packages/esp32/tools/esptool_py/*/esptool | head -1)
    "$esptool" --chip esp32 --port "$port" erase-flash >&2
    "$esptool" --chip esp32 --port "$port" --baud 460800 write-flash 0x1000 "$out/firmware.bin" >&2
    ;;
pico)
    if ! picotool info >/dev/null 2>&1; then
        "$host" touch "$port" >&2 || true
        for _ in $(seq 1 50); do
            picotool info >/dev/null 2>&1 && break
            sleep 0.2
        done
    fi
    picotool info >/dev/null 2>&1 \
        || { echo "Pico is not in BOOTSEL: hold BOOTSEL while plugging it in" >&2; exit 1; }
    picotool load -x "$out/firmware.uf2" >&2
    ;;
uno_r4)
    data=$(cd "${BVM_UNO_R4_ARDUINO:?}" && pwd)
    core=$(ls -d "$data"/packages/arduino/hardware/renesas_uno/*/ | tail -1)
    openocd=$(ls -d "$data"/packages/arduino/tools/openocd/*/ | tail -1)
    bossac=$(ls "$data"/packages/arduino/tools/bossac/*/bossac | tail -1)
    # shellcheck source=../../boards/uno_r4/swd.sh
    . "$bench/boards/uno_r4/swd.sh"
    dev=$("$host" resolve "$port" 15)
    # As in flash.sh: from the first SWD write on, every exit clears it.
    trap 'swd_set_stay_and_reset 0 || true' EXIT
    swd_set_stay_and_reset 0x07738135
    uno_wait_bootloader "$dev" || exit 1
    "$bossac" --port="${dev#/dev/}" -U -e -w "$out/firmware.bin" -R >&2
    "$host" resolve "$port" 15 >/dev/null
    swd_set_stay_and_reset 0
    trap - EXIT
    "$host" resolve "$port" 15 >/dev/null
    ;;
*) echo "flash_mpy.sh: bad board $board" >&2; exit 2 ;;
esac
