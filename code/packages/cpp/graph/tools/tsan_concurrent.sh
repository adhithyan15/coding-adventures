#!/bin/sh
# Optional Linux ThreadSanitizer run; requires an instrumentable C++ toolchain.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
CXX=${CXX:-g++}
"$CXX" -std=c++17 -O1 -g -Wall -Wextra -Werror -pedantic-errors \
    -pthread -fsanitize=thread -fno-omit-frame-pointer \
    -I "$SELF/include" -I "$SELF/../../c/iso-harness/include" \
    "$SELF/tests/concurrent_graph_test.cpp" -o "$TMP/concurrent-tsan"
timeout 120s "$TMP/concurrent-tsan"
