#!/bin/bash
# Flash a build.sh output: flash.sh <board> <out-dir> <port>
#
#   esp32   esptool over the CP2102, as arduino-cli upload would
#   uno_r4  bootloader entry over SWD, then arduino-cli upload with no touch;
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
    boot_app0=$(ls "$tools"/arduino-data/packages/esp32/hardware/esp32/*/tools/partitions/boot_app0.bin | head -1)
    "$esptool" --chip esp32 --port "$port" --baud 921600 --before default-reset --after hard-reset \
        write-flash -z --flash-mode keep --flash-freq keep --flash-size keep \
        0x1000 "$out/bvm_bench.ino.bootloader.bin" \
        0x8000 "$out/bvm_bench.ino.partitions.bin" \
        0xe000 "$boot_app0" \
        0x10000 "$out/bvm_bench.ino.bin" >&2
    ;;
uno_r4)
    # The bridge is meant to reset the RA4M1 into its bootloader when the host
    # sets 1200 baud. On our board it did not: the sketch kept running, with no
    # reset at all, so every touch-based upload failed. Instead we do over SWD
    # what that reset would do. The bootloader stays (rather than starting the
    # sketch) when VBTBKR[0] holds 0x07738135 at reset, so: halt, unlock the
    # register (PRCR = 0xA502), write the value, lock, and reset. The write
    # reports an error from this OpenOCD even though it lands; whether it
    # worked is decided by the bootloader answering, below.
    #
    # After the upload the same value must be cleared. bossac resets the
    # RA4M1 when it is done, and once in about a dozen flashes the value was
    # still there at that reset, so the bootloader stayed and the new sketch
    # never ran (the board was found halted at a bootloader address). So the
    # value is always written back to 0 over SWD and the RA4M1 reset into the
    # sketch, whatever the bootloader did with it.
    data=$(cd "${BVM_UNO_R4_ARDUINO:?}" && pwd)
    host="${BVM_BENCH_HOST:?}"
    core=$(ls -d "$data"/packages/arduino/hardware/renesas_uno/*/ | tail -1)
    openocd=$(ls -d "$data"/packages/arduino/tools/openocd/*/ | tail -1)
    bossac=$(ls "$data"/packages/arduino/tools/bossac/*/bossac | tail -1)
    swd_set_stay_and_reset() { # <VBTBKR[0] value>
        "$openocd/bin/openocd" -s "$openocd/share/openocd/scripts" \
            -f interface/cmsis-dap.cfg -f "$core/debugger/select_swd.cfg" \
            -f "$core/debugger/R7FA4M1AB.cfg" \
            -c "cmsis_dap_vid_pid 0x2341 0x1002; cmsis_dap_backend hid" \
            -c "gdb_port disabled; telnet_port disabled; tcl_port disabled" \
            -c "init; halt 700; mwh 0x4001e3fe 0xa502; catch {mww 0x4001e500 $1}; \
                mwh 0x4001e3fe 0xa500; reset run; shutdown" >&2
    }
    dev=$("$host" resolve "$port" 15)
    # From the first write on, leaving by any path (the write itself
    # failing after it landed, the bootloader silent, the upload failed, the
    # port gone) must clear the value too, or the board stays in its
    # bootloader and the next run cannot reach it. So the trap goes in
    # before the write, and comes out only after the final clear succeeds.
    trap 'swd_set_stay_and_reset 0 || true' EXIT
    swd_set_stay_and_reset 0x07738135
    ready=0
    for _ in $(seq 1 40); do
        if "$bossac" --port="${dev#/dev/}" -U -i 2>/dev/null | grep -q "SAM-BA"; then
            ready=1
            break
        fi
        sleep 0.25
    done
    [[ $ready == 1 ]] || { echo "Uno R4 bootloader did not answer after SWD entry" >&2; exit 1; }
    ARDUINO_DIRECTORIES_DATA="$data" ARDUINO_DIRECTORIES_DOWNLOADS="$data/../arduino-downloads" \
        ARDUINO_DIRECTORIES_USER="$data/../arduino-user" \
        "${BVM_ARDUINO_CLI:-arduino-cli}" upload -p "$dev" --fqbn arduino:renesas_uno:unor4wifi \
        --upload-property upload.use_1200bps_touch=false --input-dir "$out" >&2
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
