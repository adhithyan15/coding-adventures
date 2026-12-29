#!/bin/sh
# Reject temporary bridge-filter mutants using a copied-header consumer.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"
cp "$SELF/include/graph.hpp" "$SELF/include/bridges.hpp" "$TMP/include/"
CXX=${CXX:-g++}
for mode in merge split; do
    python3 - "$SELF/include/two_edge_connected_components.hpp" \
        "$TMP/include/two_edge_connected_components.hpp" "$mode" <<'PY'
from pathlib import Path
import sys
source = Path(sys.argv[1]).read_text()
needle = "if (bridge_set.find(edge) != bridge_set.end()) {"
replacement = "if (false) {" if sys.argv[3] == "merge" else "if (true) {"
mutant = source.replace(needle, replacement)
if mutant == source: raise SystemExit("bridge-filter mutation did not apply")
Path(sys.argv[2]).write_text(mutant)
PY
    "$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" \
        "$SELF/verification/two_edge_components_consumer/consumer.cpp" -o "$TMP/$mode"
    if "$TMP/$mode"; then echo "$mode mutant survived" >&2; exit 1; fi
done
echo "merge and split copied-header mutants rejected"
