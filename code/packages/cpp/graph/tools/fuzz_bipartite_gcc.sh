#!/bin/sh
# Run the bounded parity-DSU byte model under GCC ASan and UBSan.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM

CXX=${CXX:-g++}
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -O1 -g \
    -fno-omit-frame-pointer -fsanitize=address,undefined \
    -I "$SELF/include" \
    "$SELF/verification/bipartite_fuzz/fuzz_target.cpp" \
    "$SELF/verification/bipartite_fuzz/driver.cpp" \
    -o "$TMP/graph-bipartite-gcc-fuzz"
ASAN_OPTIONS=${ASAN_OPTIONS:-detect_leaks=0} "$TMP/graph-bipartite-gcc-fuzz"
