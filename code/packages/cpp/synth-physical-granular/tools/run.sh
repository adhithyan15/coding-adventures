#!/bin/sh
# Build and run the synth-physical-granular C++ tests under EVERY available C++ compiler (pure ISO),
# via the shared iso-harness (code/packages/c/iso-harness), plus strict conversion and
# stack-frame-limit verification.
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
    ISO_REQUIRE="g++ clang++"
    export ISO_REQUIRE
fi

. "$HARNESS/lib/iso-lib.sh"
iso_build_and_run cpp synth_physical_granular-tests tests/synth_physical_granular_test.cpp

STRICT_FLAGS="-std=c++17 -Wall -Wextra -Werror -Wpedantic -Wconversion"
for _cc in $(iso_compilers cpp); do
    _extra=""
    case "$_cc" in
        g++|clang++) _extra="-Wframe-larger-than=16384" ;;
    esac
    for _opt in -O0 -O2; do
        _out="$ISO_BUILD_DIR/${_cc}-strict${_opt}-synth_physical_granular-tests"
        echo "synth-physical-granular: [$_cc] strict build ($_opt -Wconversion $_extra)"
        # shellcheck disable=SC2086
        "$_cc" $_opt $STRICT_FLAGS $_extra -Iinclude -I"$HARNESS/include" tests/synth_physical_granular_test.cpp -o "$_out"
        "$_out"
    done
done
