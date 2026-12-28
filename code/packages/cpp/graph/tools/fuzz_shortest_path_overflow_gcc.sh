#!/bin/sh
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd); TMP=$(mktemp -d); trap 'rm -rf "$TMP"' EXIT HUP INT TERM
${CXX:-g++} -std=c++17 -pedantic-errors -Wall -Wextra -Werror -O1 -g -fno-omit-frame-pointer -fsanitize=address,undefined -I "$SELF/include" "$SELF/verification/shortest_path_overflow_fuzz/driver.cpp" -o "$TMP/fuzz"
ASAN_OPTIONS=${ASAN_OPTIONS:-detect_leaks=0} "$TMP/fuzz"
