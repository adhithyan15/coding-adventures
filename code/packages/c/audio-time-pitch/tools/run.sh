#!/bin/sh
# Build and run the audio-time-pitch C tests under EVERY available C compiler (pure ISO C17),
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
    ISO_REQUIRE="gcc clang"
    export ISO_REQUIRE
fi

. "$HARNESS/lib/iso-lib.sh"
iso_build_and_run c audio_time_pitch-tests tests/audio_time_pitch_test.c src/audio_time_pitch.c

STRICT_FLAGS="-std=c17 -pedantic-errors -Wall -Wextra -Werror -Wconversion"
for _cc in $(iso_compilers c); do
    _extra=""
    case "$_cc" in
        gcc|clang) _extra="-Wframe-larger-than=16384" ;;
    esac
    for _opt in -O0 -O2; do
        _out="$ISO_BUILD_DIR/${_cc}-strict${_opt}-audio_time_pitch-tests"
        echo "audio-time-pitch: [$_cc] strict build ($_opt -Wconversion $_extra)"
        # shellcheck disable=SC2086
        "$_cc" $_opt $STRICT_FLAGS $_extra -Iinclude -I"$HARNESS/include" tests/audio_time_pitch_test.c src/audio_time_pitch.c -o "$_out"
        "$_out"
    done
done
