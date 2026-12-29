#!/bin/sh
# Verify the public C++17 header closure from a directory outside the repo.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"
cp "$SELF/include/graph.hpp" "$SELF/include/graph_iterators.hpp" \
   "$SELF/include/concurrent_graph.hpp" "$TMP/include/"
CXX=${CXX:-g++}
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -pthread \
    -I "$TMP/include" "$SELF/verification/concurrent_consumer/consumer.cpp" \
    -o "$TMP/consumer"
"$TMP/consumer"
