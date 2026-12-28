#!/bin/sh
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd); TMP=$(mktemp -d); trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"; cp "$SELF/include/graph.hpp" "$TMP/include/graph.hpp"
${CXX:-g++} -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" "$SELF/verification/shortest_path_overflow_consumer/consumer.cpp" -o "$TMP/consumer"
"$TMP/consumer"
