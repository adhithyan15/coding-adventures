#!/bin/sh
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"
cp "$SELF/include/graph.hpp" "$TMP/include/"
CXX=${CXX:-g++}
for mode in count separator; do
  python3 - "$SELF/include/vertex_connectivity.hpp" "$TMP/include/vertex_connectivity.hpp" "$mode" <<'PY'
from pathlib import Path
import sys
source = Path(sys.argv[1]).read_text()
if sys.argv[3] == "count":
    mutant = source.replace("    return best;", "    return best + 1u;")
else:
    mutant = source.replace("vertex == source_vertex || vertex == sink_vertex ? infinity : 1u;", "vertex == source_vertex || vertex == sink_vertex ? infinity : 0u;")
if mutant == source: raise SystemExit("vertex-connectivity mutation did not apply")
Path(sys.argv[2]).write_text(mutant)
PY
  "$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" \
    "$SELF/verification/vertex_connectivity_consumer/consumer.cpp" -o "$TMP/$mode"
  if "$TMP/$mode"; then echo "$mode mutant survived" >&2; exit 1; fi
done
echo "wrong-count and zero-separator-capacity mutants rejected"
