#!/bin/sh
# Reject actual copied-header threshold and self-loop mutants.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"
cp "$SELF/include/graph.hpp" "$TMP/include/"
CXX=${CXX:-g++}

for mode in threshold loop; do
    python3 - "$SELF/include/bridges.hpp" "$TMP/include/bridges.hpp" "$mode" <<'PY'
from pathlib import Path
import sys

source = Path(sys.argv[1]).read_text()
if sys.argv[3] == "threshold":
    needle = "if (low[finished.node] > discovery[finished.parent]) {"
    replacement = "if (low[finished.node] >= discovery[finished.parent]) {"
else:
    needle = "std::sort(result.begin(), result.end());"
    replacement = """for (const std::string& node : graph.nodes()) {
        for (const std::string& neighbor : graph.neighbors(node)) {
            if (node == neighbor) result.emplace_back(node, node);
        }
    }
    std::sort(result.begin(), result.end());"""
if source.count(needle) != 1:
    raise SystemExit(f"bridge {sys.argv[3]} mutation target not unique")
Path(sys.argv[2]).write_text(source.replace(needle, replacement))
PY
    "$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror \
        -I "$TMP/include" \
        "$SELF/verification/bridges_consumer/consumer.cpp" -o "$TMP/$mode"
    if "$TMP/$mode"; then
        echo "$mode bridge mutant survived" >&2
        exit 1
    fi
done
echo "threshold and self-loop bridge mutants rejected"
