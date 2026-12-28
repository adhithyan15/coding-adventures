#!/bin/sh
# Reject temporary root-threshold and back-edge-stack mutants.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"
cp "$SELF/include/graph.hpp" "$TMP/include/"
CXX=${CXX:-g++}
for mode in root edge_stack; do
    python3 - "$SELF/include/biconnected_components.hpp" \
        "$TMP/include/biconnected_components.hpp" "$mode" <<'PY'
from pathlib import Path
import sys
source = Path(sys.argv[1]).read_text()
if sys.argv[3] == "root":
    needle = "if (low[node] >= discovery[ancestor]) {"
    mutant = source.replace(needle, "if (low[node] > discovery[ancestor]) {")
else:
    needle = "edge_stack.push_back(incidence.edge_id);  // tree edge"
    mutant = source.replace(needle, "static_cast<void>(incidence.edge_id);  // mutant")
if mutant == source: raise SystemExit("biconnected mutation did not apply")
Path(sys.argv[2]).write_text(mutant)
PY
    "$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" \
        "$SELF/verification/biconnected_consumer/consumer.cpp" -o "$TMP/$mode"
    if "$TMP/$mode"; then echo "$mode mutant survived" >&2; exit 1; fi
done
echo "root-threshold and tree-edge-stack mutants rejected"
