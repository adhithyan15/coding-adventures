#!/bin/sh
# Compile a consumer against copied public headers, with no repository include path.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"
cp "$SELF/include/graph.hpp" "$SELF/include/graph_iterators.hpp" "$TMP/include/"

CXX=${CXX:-g++}
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror \
    -I "$TMP/include" \
    "$SELF/verification/iterators_consumer/consumer.cpp" \
    -o "$TMP/consumer"
"$TMP/consumer"
