#!/bin/sh
# Compile a consumer against the copied public headers only.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"
cp "$SELF/include/graph.hpp" "$SELF/include/edge_connectivity.hpp" "$TMP/include/"
CXX=${CXX:-g++}
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" \
    "$SELF/verification/edge_connectivity_consumer/consumer.cpp" -o "$TMP/consumer"
"$TMP/consumer"
