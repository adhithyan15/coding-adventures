#!/bin/sh
# Reject temporary copied-header loop and same-color bipartite mutants.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"
cp "$SELF/include/graph.hpp" "$TMP/include/"
CXX=${CXX:-g++}

python3 - "$SELF/include/bipartite.hpp" "$TMP/include/bipartite.hpp" loop <<'PY'
from pathlib import Path
import sys
source = Path(sys.argv[1]).read_text()
needle = "if (neighbor == node) {\n                    return false;\n                }"
assert source.count(needle) == 1
Path(sys.argv[2]).write_text(source.replace(needle, "if (neighbor == node) {\n                    continue;\n                }"))
PY
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" \
    "$SELF/verification/bipartite_consumer/consumer.cpp" -o "$TMP/loop"
status=0
"$TMP/loop" || status=$?
[ "$status" -eq 3 ] || { echo "loop mutant was not rejected by loop control: $status" >&2; exit 1; }

python3 - "$SELF/include/bipartite.hpp" "$TMP/include/bipartite.hpp" same-color <<'PY'
from pathlib import Path
import sys
source = Path(sys.argv[1]).read_text()
needle = "} else if (found->second == node_color) {\n                    return false;\n                }"
assert source.count(needle) == 1
Path(sys.argv[2]).write_text(source.replace(needle, "} else if (found->second == node_color) {\n                    continue;\n                }"))
PY
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" \
    "$SELF/verification/bipartite_consumer/consumer.cpp" -o "$TMP/same-color"
status=0
"$TMP/same-color" || status=$?
[ "$status" -eq 4 ] || { echo "same-color mutant was not rejected by odd-cycle control: $status" >&2; exit 1; }
echo "loop and same-color copied-header mutants rejected"
