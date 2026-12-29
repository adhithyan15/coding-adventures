#!/bin/bash
# BVM21: flash a build_espruino.sh output: flash_espruino.sh <out-dir> <port>
#
# Erases the flash (so no saved code or radio setting survives from an
# earlier run), then writes firmware.bin at 0x1000. <port> is the CP2102's
# serial port; $BVM_ESP32_TOOLS as for flash.sh. The image's SHA-256 is
# compared with the one build_espruino.sh wrote in <out-dir>/firmware.sha256
# before anything is flashed. After it, run `bvm-bench espruino-setup` (which
# sweep.py does) to switch the radios off.
set -euo pipefail
if [[ $# -ne 2 ]]; then
    echo "usage: flash_espruino.sh <out-dir> <port>" >&2
    exit 2
fi
out=$(cd "$1" && pwd) port=$2
image="$out/firmware.bin"
# Hash the file that will be flashed, not whichever file the .sha256 names.
want=$(cut -d' ' -f1 "$out/firmware.sha256")
have=$(shasum -a 256 < "$image" | cut -d' ' -f1)
if [[ -z $want || "$have" != "$want" ]]; then
    echo "$image: SHA-256 $have, but firmware.sha256 says $want" >&2
    exit 1
fi
tools=$(cd "${BVM_ESP32_TOOLS:?}" && pwd)
esptool=$(ls -d "$tools"/arduino-data/packages/esp32/tools/esptool_py/*/esptool | head -1)
"$esptool" --chip esp32 --port "$port" erase-flash >&2
"$esptool" --chip esp32 --port "$port" --baud 460800 write-flash 0x1000 "$image" >&2
