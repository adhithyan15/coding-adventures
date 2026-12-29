#!/bin/sh
# Reject copied-header root-child and low-link threshold mutants.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"
cp "$SELF/include/graph.hpp" "$TMP/include/"
CXX=${CXX:-g++}

python3 - "$SELF/include/articulation_points.hpp" "$TMP/include/articulation_points.hpp" <<'PY'
from pathlib import Path
import sys
source = Path(sys.argv[1]).read_text()
needle = "parent.child_count > 1u"
assert source.count(needle) == 1
Path(sys.argv[2]).write_text(source.replace(needle, "parent.child_count > 0u"))
PY
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" \
    "$SELF/verification/articulation_consumer/consumer.cpp" -o "$TMP/root"
status=0
"$TMP/root" || status=$?
[ "$status" -eq 1 ] || { echo "root-child mutant was not rejected by one-child control: $status" >&2; exit 1; }

python3 - "$SELF/include/articulation_points.hpp" "$TMP/include/articulation_points.hpp" <<'PY'
from pathlib import Path
import sys
source = Path(sys.argv[1]).read_text()
needle = "low[finished.node] >= discovery[finished.parent]"
assert source.count(needle) == 1
Path(sys.argv[2]).write_text(source.replace(needle, "low[finished.node] > discovery[finished.parent]"))
PY
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" \
    "$SELF/verification/articulation_consumer/consumer.cpp" -o "$TMP/threshold"
status=0
"$TMP/threshold" || status=$?
[ "$status" -eq 2 ] || { echo "threshold mutant was not rejected by equality control: $status" >&2; exit 1; }
echo "root-child and low-link-threshold copied-header mutants rejected"
