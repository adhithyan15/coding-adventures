#!/bin/bash
# first_flash.sh <image-dir> [wait-seconds]: put the bench on an Uno R4 WiFi
# whose current sketch drives the RA4M1's own USB.
#
# Why a separate first flash
# --------------------------
# The board's USB connector goes through a switch driven by one RA4M1 pin:
# either to the RA4M1's own USB, or to the ESP32-S3 bridge that flash.sh
# talks to (serial and the CMSIS-DAP probe, USB 2341:1002). A sketch that
# uses native USB (it enumerates as 2341:006d) takes the connector, and
# then the bridge is not there to flash through.
#
# Holding RESET while plugging the board in brings the bridge up, but only
# while RESET is held: when it is released the RA4M1's bootloader waits
# about half a second, starts the sketch, and the sketch takes the
# connector back. A 1200-baud "touch" did reset the RA4M1, but on a Mac's
# root port the host then never saw the bridge, and the replug that
# recovers the port also clears the bootloader's state.
#
# What works is to catch the RA4M1 over SWD inside that half-second: as
# soon as the bridge appears, repeatedly halt the RA4M1 and set the
# bootloader's "stay" value (boards/uno_r4/swd.sh), until the bootloader
# answers. Then flash.sh uploads the bench as usual. The bench does not use
# native USB, so the bridge keeps the connector from then on and every
# later reflash is unattended. On our board the catch took 16 attempts.
#
# Usage: start this script, then hold RESET, plug the board in, and release
# RESET. Needs BVM_UNO_R4_ARDUINO and BVM_BENCH_HOST, as flash.sh does.
# Touches only USB 2341:1002.
set -euo pipefail

image=${1:?usage: first_flash.sh <image-dir> [wait-seconds]}
wait_s=${2:-300}
here=$(cd "$(dirname "$0")" && pwd)
bench=$(cd "$here/../.." && pwd)
data=$(cd "${BVM_UNO_R4_ARDUINO:?}" && pwd)
host="${BVM_BENCH_HOST:?}"
core=$(ls -d "$data"/packages/arduino/hardware/renesas_uno/*/ | tail -1)
openocd=$(ls -d "$data"/packages/arduino/tools/openocd/*/ | tail -1)
bossac=$(ls "$data"/packages/arduino/tools/bossac/*/bossac | tail -1)
# shellcheck source=boards/uno_r4/swd.sh
. "$here/swd.sh"

bridge_present() { "$host" resolve usb:2341:1002 0 >/dev/null 2>&1; }
bootloader_answers() { # <device path>; a short window, unlike uno_wait_bootloader
    local _
    for _ in 1 2 3 4 5 6 7 8; do
        "$bossac" --port="${1#/dev/}" -U -i 2>/dev/null | grep -q "SAM-BA" && return 0
        sleep 0.25
    done
    return 1
}

deadline=$(($(date +%s) + wait_s))
echo "waiting for the bridge (hold RESET, plug the board in, release RESET)" >&2
caught=0 attempts=0
while [ "$(date +%s)" -lt "$deadline" ]; do
    if ! bridge_present; then
        sleep 0.1
        continue
    fi
    attempts=$((attempts + 1))
    if swd_set_stay_and_reset 0x07738135 >/dev/null 2>&1; then
        dev=$("$host" resolve usb:2341:1002 3) || continue
        if bootloader_answers "$dev"; then
            caught=1
            break
        fi
    fi
done
if [ "$caught" != 1 ]; then
    echo "no bootloader after $attempts SWD attempts in ${wait_s}s; replug and try again" >&2
    exit 1
fi
echo "bootloader held after $attempts SWD attempts; flashing $image" >&2
exec "$bench/flash.sh" uno_r4 "$image" usb:2341:1002
