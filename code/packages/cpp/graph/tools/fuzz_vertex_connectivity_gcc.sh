#!/bin/sh
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
CXX=${CXX:-g++}
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -O1 -g -fno-omit-frame-pointer \
  -fsanitize=address,undefined -I "$SELF/include" \
  "$SELF/verification/vertex_connectivity_fuzz/fuzz_target.cpp" \
  "$SELF/verification/vertex_connectivity_fuzz/driver.cpp" -o "$TMP/vertex-connectivity-fuzz"
ASAN_OPTIONS=${ASAN_OPTIONS:-detect_leaks=0} "$TMP/vertex-connectivity-fuzz"
