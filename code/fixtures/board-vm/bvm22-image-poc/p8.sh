#!/bin/sh
# P8 evidence for BVM22a: the witnessed dispatch compiles to the same machine
# code as a dispatch written by hand for the same features, and an image
# holds no HAL code for a feature it does not list.
#
# What it does, per target:
#
#   1. links four bare-metal images (src/bin/p8_*.rs);
#   2. compares the code of each witnessed image with its hand-written twin,
#      instruction by instruction (p8_compare.py says exactly what counts
#      as the same);
#   3. lists the "hardware" functions (hw_*) each image kept.
#
# It fails (exit 1) if a pair differs, if the GPIO-and-time image kept any
# PWM or flash function, or if the full image lost its PWM functions (which
# would mean the check could not see them at all).
#
# Usage: ./p8.sh            (from this directory; needs no board)
#        TOOLCHAIN=1.100.0 TARGETS="thumbv6m-none-eabi" ./p8.sh
set -eu

TOOLCHAIN="${TOOLCHAIN:-1.100.0}"
TARGETS="${TARGETS:-thumbv6m-none-eabi thumbv7em-none-eabihf}"
TARGET_DIR="${CARGO_TARGET_DIR:-target}"

cd "$(dirname "$0")"

sysroot="$(rustc "+$TOOLCHAIN" --print sysroot)"
host="$(rustc "+$TOOLCHAIN" -vV | sed -n 's/^host: //p')"
tools="$sysroot/lib/rustlib/$host/bin"
for tool in llvm-objdump llvm-nm llvm-size; do
    if [ ! -x "$tools/$tool" ]; then
        echo "p8.sh: $tools/$tool is missing (rustup component add llvm-tools)" >&2
        exit 1
    fi
done

status=0
for target in $TARGETS; do
    echo "== $target"
    cargo "+$TOOLCHAIN" build --offline --locked --release \
        --target "$target" --features p8-images --bins >/dev/null
    out="$TARGET_DIR/$target/release"

    for image in gpio-time full; do
        witnessed="$out/p8-$image-witnessed"
        handwritten="$out/p8-$image-handwritten"
        size_w="$("$tools/llvm-size" "$witnessed" | awk 'NR==2 {print $1}')"
        size_h="$("$tools/llvm-size" "$handwritten" | awk 'NR==2 {print $1}')"
        if [ "$size_w" != "$size_h" ]; then
            echo "  $image: FAIL, $size_w bytes of code witnessed, $size_h hand-written"
            status=1
            continue
        fi
        if verdict="$(python3 p8_compare.py "$tools/llvm-objdump" "$witnessed" "$handwritten")"; then
            echo "  $image ($size_w bytes of code, both): $verdict"
        else
            echo "  $image: $verdict"
            status=1
        fi
    done

    for image in gpio-time-witnessed full-witnessed; do
        kept="$("$tools/llvm-nm" --demangle "$out/p8-$image" |
            sed -n 's/.*::\(hw_[a-z_]*\)$/\1/p' | sort | tr '\n' ' ')"
        echo "  $image keeps: $kept"
        case "$image:$kept" in
        gpio-time-witnessed:*hw_pwm* | gpio-time-witnessed:*hw_flash*)
            echo "  FAIL: HAL code for a feature the image does not list"
            status=1
            ;;
        full-witnessed:*hw_pwm_set_duty*hw_pwm_stop*) ;;
        full-witnessed:*)
            echo "  FAIL: the full image lost its PWM code, so the check proves nothing"
            status=1
            ;;
        esac
    done
done
exit "$status"
