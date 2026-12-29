#!/bin/sh
# Compile a copied public header from an isolated directory as a C++17 client.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
cp "$SELF/include/graph.hpp" "$TMP/graph.hpp"
cp "$SELF/tests/cycle_consumer.cpp.txt" "$TMP/main.cpp"
cd "$TMP"
env -u CPATH -u CPLUS_INCLUDE_PATH "${CXX:-g++}" -std=c++17 -Wall -Wextra \
    -Werror -pedantic -I"$TMP" main.cpp -o consumer
./consumer
printf '%s\n' 'copied-header C++17 consumer PASS'
