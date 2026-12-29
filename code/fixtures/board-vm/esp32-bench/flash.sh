#!/bin/bash
# Flash a build.sh output: flash.sh <board> <out-dir> <port>
#
#   esp32   esptool over the CP2102, as arduino-cli upload would. Every
#           file written comes from <out-dir> (arduino-cli copies the
#           core's boot_app0.bin there), so a caller that has hashed the
#           build directory has hashed everything that reaches the flash.
#   uno_r4  bootloader entry over SWD, then arduino-cli upload with no touch
#           of exactly <out-dir>/bvm_bench.ino.bin (--input-file: bossac
#           writes that file and no other; --input-dir chose the same file
#           by name, checked with arduino-cli 1.3.1's -v output);
#           <port> is usb:2341:1002 (the R4 WiFi's ESP32-S3 USB bridge, which
#           also serves CMSIS-DAP). The very first flash of a board whose
#           firmware owns the RA4M1's native USB needs RESET held while
#           plugging it in (see the README).
#   pico    1200-baud touch (or "#B") into the USB bootloader, then picotool;
#           <port> is usb:2e8a:000a. The very first flash of a board running
#           other firmware needs BOOTSEL held while plugging it in.
set -euo pipefail
board=$1 out=$(cd "$2" && pwd) port=$3
case "$board" in
esp32)
    tools=$(cd "${BVM_ESP32_TOOLS:?}" && pwd)
    esptool=$(ls -d "$tools"/arduino-data/packages/esp32/tools/esptool_py/*/esptool | head -1)
    boot_app0="$out/boot_app0.bin"
    [[ -f "$boot_app0" ]] || { echo "$out has no boot_app0.bin" >&2; exit 1; }
    "$esptool" --chip esp32 --port "$port" --baud 921600 --before default-reset --after hard-reset \
        write-flash -z --flash-mode keep --flash-freq keep --flash-size keep \
        0x1000 "$out/bvm_bench.ino.bootloader.bin" \
        0x8000 "$out/bvm_bench.ino.partitions.bin" \
        0xe000 "$boot_app0" \
        0x10000 "$out/bvm_bench.ino.bin" >&2
    ;;
uno_r4)
    # See boards/uno_r4/swd.sh for why the bootloader is entered over SWD.
    data=$(cd "${BVM_UNO_R4_ARDUINO:?}" && pwd)
    host="${BVM_BENCH_HOST:?}"
    core=$(ls -d "$data"/packages/arduino/hardware/renesas_uno/*/ | tail -1)
    openocd=$(ls -d "$data"/packages/arduino/tools/openocd/*/ | tail -1)
    bossac=$(ls "$data"/packages/arduino/tools/bossac/*/bossac | tail -1)
    # shellcheck source=boards/uno_r4/swd.sh
    . "$(dirname "$0")/boards/uno_r4/swd.sh"
    dev=$("$host" resolve "$port" 15)
    # From the first write on, leaving by any path (the write itself
    # failing after it landed, the bootloader silent, the upload failed, the
    # port gone) must clear the value too, or the board stays in its
    # bootloader and the next run cannot reach it. So the trap goes in
    # before the write, and comes out only after the final clear succeeds.
    trap 'swd_set_stay_and_reset 0 || true' EXIT
    swd_set_stay_and_reset 0x07738135
    uno_wait_bootloader "$dev" || exit 1
    ARDUINO_DIRECTORIES_DATA="$data" ARDUINO_DIRECTORIES_DOWNLOADS="$data/../arduino-downloads" \
        ARDUINO_DIRECTORIES_USER="$data/../arduino-user" \
        "${BVM_ARDUINO_CLI:-arduino-cli}" upload -p "$dev" --fqbn arduino:renesas_uno:unor4wifi \
        --upload-property upload.use_1200bps_touch=false --input-file "$out/bvm_bench.ino.bin" >&2
    "$host" resolve "$port" 15 >/dev/null
    swd_set_stay_and_reset 0
    trap - EXIT
    "$host" resolve "$port" 15 >/dev/null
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
