#!/bin/sh
# Run a bounded deterministic Euler trail byte campaign under ASan and UBSan.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
CXX=${CXX:-g++}
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -O1 -g \
    -fno-omit-frame-pointer -fsanitize=address,undefined -I "$SELF/include" \
    "$SELF/verification/eulerian_fuzz/fuzz_target.cpp" \
    "$SELF/verification/eulerian_fuzz/driver.cpp" -o "$TMP/graph-eulerian-fuzz"
ASAN_OPTIONS=${ASAN_OPTIONS:-detect_leaks=0} "$TMP/graph-eulerian-fuzz"
