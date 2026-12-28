#!/bin/sh
# Run deterministic simple-cycle replay under GCC ASan/UBSan.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
CXX=${CXX:-g++}
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -O1 -g \
    -fno-omit-frame-pointer -fsanitize=address,undefined -I "$SELF/include" \
    "$SELF/verification/biconnected_fuzz/fuzz_target.cpp" \
    "$SELF/verification/biconnected_fuzz/driver.cpp" -o "$TMP/biconnected-fuzz"
ASAN_OPTIONS=${ASAN_OPTIONS:-detect_leaks=0} "$TMP/biconnected-fuzz"
