#!/bin/sh
# Reject faulty min-cut count and zero-capacity mutants via copied-header consumer.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"
cp "$SELF/include/graph.hpp" "$TMP/include/"
CXX=${CXX:-g++}
for mode in count cut; do
    python3 - "$SELF/include/edge_connectivity.hpp" "$TMP/include/edge_connectivity.hpp" "$mode" <<'PY'
from pathlib import Path
import sys
source = Path(sys.argv[1]).read_text()
if sys.argv[3] == "count":
    needle = "    return best;"
    mutant = source.replace(needle, "    return best + 1u;")
else:
    mutant = source.replace("capacity[left][right] = 1u;", "capacity[left][right] = 0u;")
    mutant = mutant.replace("capacity[right][left] = 1u;", "capacity[right][left] = 0u;")
if mutant == source: raise SystemExit("edge-connectivity mutation did not apply")
Path(sys.argv[2]).write_text(mutant)
PY
    "$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" \
        "$SELF/verification/edge_connectivity_consumer/consumer.cpp" -o "$TMP/$mode"
    if "$TMP/$mode"; then echo "$mode mutant survived" >&2; exit 1; fi
done
echo "faulty-count and zero-capacity cut mutants rejected"
