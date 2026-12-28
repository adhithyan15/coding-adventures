#!/bin/bash
set -euo pipefail

fixture_dir=$(cd "$(dirname "$0")" && pwd)
bench_dir=$(cd "${BVM_ESP32_BENCH_DIR:?point to the local ESP32 bench toolchain directory}" && pwd)
arduino_cli="${BVM_ARDUINO_CLI:-arduino-cli}"
build_dir="$bench_dir/${1:-firmware-build}"

. "$bench_dir/esp32-tools/export-esp.sh"
# Use an explicit build directory for boot-enabled artifacts.
if [[ -n "${BVM_ESP32_EMBEDDED_MODULE:-}" ]]; then
    test -n "${1:-}" || { echo "Select a separate embedded build directory" >&2; exit 1; }
    boot_dir=$(cd "$(dirname "$BVM_ESP32_EMBEDDED_MODULE")" && pwd)
    export BVM_ESP32_EMBEDDED_MODULE="$boot_dir/$(basename "$BVM_ESP32_EMBEDDED_MODULE")"
    set -- --features embedded-boot
else
    set --
fi
mkdir -p "$build_dir"
CARGO_TARGET_DIR="$bench_dir/target-xtensa" cargo +bvm-esp build --locked --offline \
    --manifest-path "$fixture_dir/Cargo.toml" -Z build-std=core --target xtensa-esp32-none-elf \
    --release "$@"

tool_dir="$bench_dir/esp32-tools/arduino-data/packages/esp32/tools/esp-x32/2610/bin"
archive="$bench_dir/target-xtensa/xtensa-esp32-none-elf/release/libboard_vm_esp32_dual_link_bench.a"
private_archive="$build_dir/libboard_vm_esp32_private.a"
# Keep Rust's weak C-library helpers private to the static library. The ESP SDK
# uses its own cache-safe libc at boot, including while the SPI flash cache is off.
"$tool_dir/xtensa-esp-elf-nm" --defined-only "$archive" \
    | awk '$2 == "W" && $3 ~ /^[a-z][a-zA-Z0-9_]*$/ {print $3, "bvm_internal_" $3}' \
    | sort -u > "$build_dir/private-symbols.txt"
test -s "$build_dir/private-symbols.txt"
"$tool_dir/xtensa-esp-elf-objcopy" --redefine-syms="$build_dir/private-symbols.txt" \
    "$archive" "$private_archive"

export ARDUINO_DIRECTORIES_DATA="$bench_dir/esp32-tools/arduino-data"
export ARDUINO_DIRECTORIES_DOWNLOADS="$bench_dir/esp32-tools/arduino-downloads"
export ARDUINO_DIRECTORIES_USER="$bench_dir/esp32-tools/arduino-user"
"$arduino_cli" compile --fqbn esp32:esp32:esp32:FlashSize=4M,PartitionScheme=default \
    --build-path "$build_dir" \
    --build-property "compiler.libraries.ldflags=$private_archive" \
    "$fixture_dir/board_vm_dual_link"

"$tool_dir/xtensa-esp-elf-objdump" -t "$build_dir/board_vm_dual_link.ino.elf" \
    | awk '$NF ~ /^(memcpy|memmove|memset|memcmp|strlen)$/ {print}' \
    > "$build_dir/link-symbols.txt"
awk '
    $4 == ".iram0.text" || ($4 == "*ABS*" && $1 ~ /^4000/) {safe++}
    END {if (NR != 5 || safe != NR) {print "ESP32 libc must be in IRAM or ROM"; exit 1}}
' "$build_dir/link-symbols.txt"

if [[ -n "${BVM_ESP32_EMBEDDED_MODULE:-}" ]]; then
    python3 - "$BVM_ESP32_EMBEDDED_MODULE" "$build_dir/board_vm_dual_link.ino.bin" <<'PY'
from hashlib import sha256
from pathlib import Path
from sys import argv

module, image = (Path(path).read_bytes() for path in argv[1:])
if image.count(module) != 1:
    raise SystemExit("expected one exact copy of the selected BVM1 module in the image")
print(f"Embedded module {len(module)} bytes SHA-256 {sha256(module).hexdigest()}")
print(f"Application image {len(image)} bytes SHA-256 {sha256(image).hexdigest()}")
PY
fi
