#!/bin/sh
# The P8 comparisons of p8.sh and p8_real_runtime.sh for the ESP32 (Xtensa
# LX6). The images cannot be linked without the vendor's linker, so this
# compares the compiler's assembly (`--emit asm`, with the link step replaced
# by `true`). It therefore says nothing about what the linker removes; the
# ARM scripts show that.
#
# Usage: ./p8_xtensa.sh WORK    (WORK as left by ./p8_real_runtime.sh WORK)
#        TOOLCHAIN=bvm-esp ./p8_xtensa.sh WORK
set -eu

TOOLCHAIN="${TOOLCHAIN:-bvm-esp}"
TARGET=xtensa-esp32-none-elf
work="$(cd "${1:?usage: p8_xtensa.sh WORK}" && pwd)"
here="$(cd "$(dirname "$0")" && pwd)"

emit() { # manifest directory, target directory, extra cargo arguments
    dir="$1" target="$2"
    shift 2
    (cd "$dir" && CARGO_TARGET_DIR="$target" cargo "+$TOOLCHAIN" rustc --offline --release \
        --target "$TARGET" -Z build-std=core "$@" -- --emit asm -C linker=/usr/bin/true \
        >/dev/null 2>&1)
}
listing() { find "$1" -name "$2.s" | head -n 1; }

echo "== the model: witnessed against hand-written"
for image in gpio-time full; do
    for form in witnessed handwritten; do
        emit "$here" "$work/xt-poc" --features p8-images --bin "p8-$image-$form"
    done
    under="$(echo "$image" | tr - _)"
    echo "$image:"
    python3 "$here/real-runtime/compare_asm.py" \
        "$(listing "$work/xt-poc" "p8_${under}_witnessed")" \
        "$(listing "$work/xt-poc" "p8_${under}_handwritten")"
done

echo "== the real runtime: today's dispatch against the guarded one"
for name in plain-all guarded-all guarded-blink; do
    emit "$work/image-$name" "$work/xt-$name"
done
echo "every feature present:"
python3 "$here/real-runtime/compare_asm.py" \
    "$(listing "$work/xt-plain-all" image_plain_all)" \
    "$(listing "$work/xt-guarded-all" image_guarded_all)"
echo "GPIO and time only:"
python3 "$here/real-runtime/compare_asm.py" \
    "$(listing "$work/xt-plain-all" image_plain_all)" \
    "$(listing "$work/xt-guarded-blink" image_guarded_blink)"
