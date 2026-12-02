#!/bin/sh
# Build and run the daw-time-fx tests under EVERY available C compiler (pure ISO),
# via the shared iso-harness (code/packages/c/iso-harness), plus strict
# -Wconversion and -Wframe-larger-than=16384 verification.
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
iso_build_and_run c daw_time_fx-tests tests/daw_time_fx_test.c src/daw_time_fx.c

_strict_flags="-std=c17 -Wall -Wextra -Werror -Wpedantic -Wconversion -Wframe-larger-than=16384 -Iinclude -I$HARNESS/include"
_compilers=$(iso_compilers c)
mkdir -p _build
for _cc in $_compilers; do
    for _opt in -O0 -O2; do
        _out="_build/${_cc}-daw_time_fx-strict${_opt}"
        echo "strict-check: [$_cc $_opt] compiling with -Wconversion -Wframe-larger-than=16384"
        # shellcheck disable=SC2086
        "$_cc" $_opt $_strict_flags tests/daw_time_fx_test.c src/daw_time_fx.c -o "$_out"
        echo "strict-check: [$_cc $_opt] running strict binary"
        "$_out"
    done
done
