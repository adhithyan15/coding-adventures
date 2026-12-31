#!/bin/sh
# Build and run the audio-edit-core tests under EVERY available C compiler (pure ISO),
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
# libm is a separate library on ELF/Mach-O hosts; MinGW/MSYS/Cygwin and the MSVC
# target (Windows clang) either bundle it in the CRT or have no m.lib at all.
case "$(uname -s 2>/dev/null)" in
    MINGW*|MSYS*|CYGWIN*|Windows_NT) ISO_LINK_ARGS="" ;;
    *) ISO_LINK_ARGS="-lm" ;;
esac
export ISO_INCLUDE ISO_LINK_ARGS

if [ "${CI:-}" = "true" ] && [ "$(uname)" = "Linux" ]; then
    ISO_REQUIRE="gcc clang"
    export ISO_REQUIRE
fi

. "$HARNESS/lib/iso-lib.sh"
iso_build_and_run c audio_edit_core-tests tests/audio_edit_core_test.c src/audio_edit_core.c

STRICT_FLAGS="-std=c17 -Wall -Wextra -Werror -pedantic-errors -Wconversion"
for _cc in $(iso_compilers c); do
    _extra=""
    case "$_cc" in
        gcc|clang) _extra="-Wframe-larger-than=16384" ;;
    esac
    for _opt in -O0 -O2; do
        _out="$ISO_BUILD_DIR/${_cc}-strict${_opt}-audio_edit_core-tests"
        echo "audio-edit-core: [$_cc] strict build ($_opt -Wconversion $_extra)"
        # shellcheck disable=SC2086
        "$_cc" $_opt $STRICT_FLAGS $_extra -Iinclude -I"$HARNESS/include" tests/audio_edit_core_test.c src/audio_edit_core.c $ISO_LINK_ARGS -o "$_out"
        "$_out"
    done
done
