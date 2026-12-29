#!/bin/sh
# Compile a consumer against copied public graph headers only.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"
cp "$SELF/include/graph.hpp" "$SELF/include/bridges.hpp" \
    "$SELF/include/two_edge_connected_components.hpp" "$TMP/include/"
CXX=${CXX:-g++}
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" \
    "$SELF/verification/two_edge_components_consumer/consumer.cpp" -o "$TMP/consumer"
"$TMP/consumer"
