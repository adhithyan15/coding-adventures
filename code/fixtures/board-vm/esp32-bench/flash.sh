#!/bin/bash
# Flash a build.sh output to the ESP32: flash.sh <out-dir> <port>
# Writes the bootloader, partition table, boot_app0 and application exactly
# as arduino-cli upload would, at 921600 baud.
set -euo pipefail
out=$(cd "$1" && pwd) port=$2
tools=$(cd "${BVM_ESP32_TOOLS:?}" && pwd)
esptool=$(ls -d "$tools"/arduino-data/packages/esp32/tools/esptool_py/*/esptool | head -1)
boot_app0=$(ls "$tools"/arduino-data/packages/esp32/hardware/esp32/*/tools/partitions/boot_app0.bin | head -1)
"$esptool" --chip esp32 --port "$port" --baud 921600 --before default-reset --after hard-reset \
    write-flash -z --flash-mode keep --flash-freq keep --flash-size keep \
    0x1000 "$out/bvm_bench.ino.bootloader.bin" \
    0x8000 "$out/bvm_bench.ino.partitions.bin" \
    0xe000 "$boot_app0" \
    0x10000 "$out/bvm_bench.ino.bin" >&2
