#!/bin/sh
# Build and run the daw-eq-dynamics tests under EVERY available C compiler (pure ISO),
# via the shared iso-harness (code/packages/c/iso-harness), plus strict conversion
# and stack-frame bounds checks.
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
iso_build_and_run c daw_eq_dynamics-tests tests/daw_eq_dynamics_test.c src/daw_eq_dynamics.c

_compilers=$(iso_compilers c)
for _cc in $_compilers; do
    for _opt in -O0 -O2; do
        _strict_out="$ISO_BUILD_DIR/${_cc}-daw_eq_dynamics-strict${_opt}"
        echo "iso-harness: [$_cc] strict check ($_opt -Wconversion -Wframe-larger-than=16384)"
        "$_cc" "$_opt" -std=c17 -pedantic-errors -Wall -Wextra -Werror -Wpedantic -Wconversion -Wframe-larger-than=16384 \
            -Iinclude -I"$HARNESS/include" \
            tests/daw_eq_dynamics_test.c src/daw_eq_dynamics.c -o "$_strict_out"
        "$_strict_out"
    done
done
