#!/bin/sh
# Reject a copied-header DFS-order mutant with the public consumer.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"
cp "$SELF/include/graph.hpp" "$TMP/include/"
python3 - "$SELF/include/graph_iterators.hpp" "$TMP/include/graph_iterators.hpp" <<'PY'
from pathlib import Path
import sys
source = Path(sys.argv[1]).read_text()
needle = "            std::reverse(neighbors.begin(), neighbors.end());\n"
assert source.count(needle) == 1
Path(sys.argv[2]).write_text(source.replace(needle, ""))
PY
CXX=${CXX:-g++}
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" \
    "$SELF/verification/iterators_consumer/consumer.cpp" -o "$TMP/dfs-order"
status=0
"$TMP/dfs-order" || status=$?
[ "$status" -eq 2 ] || { echo "DFS-order mutant was not rejected by eager parity control: $status" >&2; exit 1; }
echo "DFS-order copied-header mutant rejected"
