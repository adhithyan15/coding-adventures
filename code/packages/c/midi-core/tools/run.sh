#!/bin/sh
# Build and run the midi-core C tests under EVERY available C compiler (pure ISO),
# via the shared iso-harness (code/packages/c/iso-harness), plus strict conversion
# and stack-frame size checks.
set -e
SELF=$(cd "$(dirname "$0")/.." && pwd)
cd "$SELF"

d="$SELF"
while [ "$d" != "/" ] && [ ! -d "$d/code/packages/c/iso-harness" ]; do
    d=$(dirname "$d")
done
HARNESS="$d/code/packages/c/iso-harness"
if [ ! -f "$HARNESS/lib/iso-lib.sh" ]; then
    echo "iso-harness not found (searched upward from $SELF)" >&2
    exit 1
fi

ISO_INCLUDE="include $HARNESS/include"
export ISO_INCLUDE

if [ "${CI:-}" = "true" ] && [ "$(uname)" = "Linux" ]; then
    ISO_REQUIRE="gcc clang"
    export ISO_REQUIRE
fi

. "$HARNESS/lib/iso-lib.sh"
iso_build_and_run c midi_core-tests tests/midi_core_test.c src/midi_core.c

_compilers=$(iso_compilers c)
for _cc in $_compilers; do
    for _opt in -O0 -O2; do
        _out="$ISO_BUILD_DIR/${_cc}-strict${_opt}-midi_core-tests"
        echo "strict-check: [$_cc $_opt] compiling midi_core-tests (-Wconversion -Wframe-larger-than=16384)"
        "$_cc" -std=c17 -pedantic-errors "$_opt" -Wall -Wextra -Werror -Wpedantic -Wconversion -Wframe-larger-than=16384 \
            -Iinclude "-I$HARNESS/include" tests/midi_core_test.c src/midi_core.c -o "$_out"
        echo "strict-check: [$_cc $_opt] running midi_core-tests"
        "$_out"
    done
done
