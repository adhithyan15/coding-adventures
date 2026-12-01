#!/bin/sh
# Build and run the daw-envelope-lfo C++ tests under EVERY available C++ compiler
# (pure ISO C++17) via the shared iso-harness, plus -O0 and -O2 strict conversion
# and stack-frame-limit verification.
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
iso_build_and_run cpp daw_envelope_lfo-tests tests/daw_envelope_lfo_test.cpp

STRICT_FLAGS="-std=c++17 -Wall -Wextra -Werror -Wpedantic -Wconversion -Wframe-larger-than=16384"
for _cxx in $(iso_compilers cpp); do
    case "$_cxx" in
        g++|clang++)
            for _opt in -O0 -O2; do
                _out="$ISO_BUILD_DIR/${_cxx}-strict${_opt}-daw_envelope_lfo-tests"
                echo "daw-envelope-lfo: [$_cxx $_opt] strict build (-Wconversion -Wframe-larger-than=16384)"
                # shellcheck disable=SC2086
                "$_cxx" $_opt $STRICT_FLAGS -Iinclude -I"$HARNESS/include" tests/daw_envelope_lfo_test.cpp -o "$_out"
                "$_out"
            done
            ;;
    esac
done
