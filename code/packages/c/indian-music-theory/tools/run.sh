#!/bin/sh
# Build and run the indian-music-theory tests under EVERY available C compiler
# (pure ISO), via the shared iso-harness (code/packages/c/iso-harness), plus
# strict conversion and stack-frame-limit verification.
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
iso_build_and_run c indian_music_theory-tests tests/indian_music_theory_test.c src/indian_music_theory.c

STRICT_FLAGS="-std=c17 -pedantic-errors -Wall -Wextra -Werror -Wpedantic -Wconversion"
for _cc in $(iso_compilers c); do
    _extra=""
    case "$_cc" in
        gcc|clang) _extra="-Wframe-larger-than=16384" ;;
    esac
    for _opt in -O0 -O2; do
        _out="$ISO_BUILD_DIR/${_cc}-strict${_opt}-indian_music_theory-tests"
        echo "indian-music-theory: [$_cc] strict build ($_opt -Wconversion $_extra)"
        # shellcheck disable=SC2086
        "$_cc" $_opt $STRICT_FLAGS $_extra -Iinclude -I"$HARNESS/include" tests/indian_music_theory_test.c src/indian_music_theory.c -o "$_out"
        "$_out"
    done
done
