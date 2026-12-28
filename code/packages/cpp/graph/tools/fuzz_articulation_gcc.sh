#!/bin/sh
# Run the bounded byte model under GCC AddressSanitizer and UBSan.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM

CXX=${CXX:-g++}
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -O1 -g \
    -fno-omit-frame-pointer -fsanitize=address,undefined \
    -I "$SELF/include" \
    "$SELF/verification/articulation_fuzz/fuzz_target.cpp" \
    "$SELF/verification/articulation_fuzz/driver.cpp" \
    -o "$TMP/graph-articulation-gcc-fuzz"
ASAN_OPTIONS=${ASAN_OPTIONS:-detect_leaks=0} "$TMP/graph-articulation-gcc-fuzz"
