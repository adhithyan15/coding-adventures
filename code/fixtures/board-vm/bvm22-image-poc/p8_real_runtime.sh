#!/bin/sh
# P8 evidence on the real interpreter: what a constant feature test in every
# dispatch arm costs when the feature is present (nothing), and what it
# removes when the feature is absent.
#
# It copies board-vm-ir and board-vm-runtime into a work directory, lets
# real-runtime/gen.py add the test to one copy, links four bare-metal images
# and compares them. Nothing in the repository is changed. See gen.py for
# exactly what is edited and why this stands in for BVM22a's witnesses.
#
# Usage: ./p8_real_runtime.sh WORK     (WORK must not exist yet)
#        TOOLCHAIN=1.100.0 TARGET=thumbv6m-none-eabi ./p8_real_runtime.sh WORK
set -eu

TOOLCHAIN="${TOOLCHAIN:-1.100.0}"
TARGET="${TARGET:-thumbv6m-none-eabi}"
work="${1:?usage: p8_real_runtime.sh WORK}"
here="$(cd "$(dirname "$0")" && pwd)"
rust="$here/../../../packages/rust"

if [ -e "$work" ]; then
    echo "p8_real_runtime.sh: $work exists; give a new directory" >&2
    exit 1
fi
mkdir -p "$work/ir" "$work/runtime-plain" "$work/runtime-guarded"
work="$(cd "$work" && pwd)"
cp -R "$rust/board-vm-ir/src" "$work/ir/src"
printf '[package]\nname = "board-vm-ir"\nversion = "0.1.0"\nedition = "2021"\n[lib]\npath = "src/lib.rs"\n' \
    >"$work/ir/Cargo.toml"
for variant in plain guarded; do
    cp -R "$rust/board-vm-runtime/src" "$work/runtime-$variant/src"
    cp "$rust/board-vm-runtime/Cargo.toml" "$work/runtime-$variant/Cargo.toml"
done
python3 "$here/real-runtime/gen.py" "$work"

sysroot="$(rustc "+$TOOLCHAIN" --print sysroot)"
host="$(rustc "+$TOOLCHAIN" -vV | sed -n 's/^host: //p')"
tools="$sysroot/lib/rustlib/$host/bin"

image() { echo "$work/target-$1/$TARGET/release/image-$1"; }

echo "== $TARGET, opt-level s, LTO, panic=abort, Runtime<_, 16, 8>"
for name in plain-all guarded-all plain-blink guarded-blink; do
    (cd "$work/image-$name" && CARGO_TARGET_DIR="$work/target-$name" \
        cargo "+$TOOLCHAIN" build --offline --release --target "$TARGET" >/dev/null 2>&1)
    bytes="$("$tools/llvm-size" "$(image "$name")" | awk 'NR==2 {print $1}')"
    kept="$("$tools/llvm-nm" --demangle "$(image "$name")" |
        sed -n 's/.*::hw_\([a-z_]*\)$/\1/p' | sort | tr '\n' ' ')"
    echo "  $name: $bytes bytes of code; hardware kept: $kept"
done
echo "today's dispatch against the guarded one, every feature present:"
python3 "$here/real-runtime/compare.py" "$tools/llvm-objdump" "$(image plain-all)" "$(image guarded-all)"
echo "today's dispatch against the guarded one, GPIO and time only:"
python3 "$here/real-runtime/compare.py" "$tools/llvm-objdump" "$(image plain-blink)" "$(image guarded-blink)"
