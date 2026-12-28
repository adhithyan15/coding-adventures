#!/bin/sh
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd); TMP=$(mktemp -d); trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"; cp "$SELF/include/graph.hpp" "$TMP/include/graph.hpp"
python3 - "$TMP/include/graph.hpp" <<'PY'
from pathlib import Path
import sys
p=Path(sys.argv[1]); s=p.read_text()
needle='if (!std::isfinite(edge.weight) || edge.weight < 0.0)'
mutant=s.replace(needle, 'if (false && (!std::isfinite(edge.weight) || edge.weight < 0.0))')
if mutant==s: raise SystemExit('weight-precondition mutation did not apply')
p.write_text(mutant)
PY
${CXX:-g++} -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" \
  "$SELF/verification/shortest_path_weight_consumer/consumer.cpp" -o "$TMP/mutant"
if "$TMP/mutant"; then echo 'missing-weight-check mutant survived' >&2; exit 1; fi
echo 'missing-weight-check mutant rejected'
