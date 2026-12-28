#!/bin/sh
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd); TMP=$(mktemp -d); trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"; cp "$SELF/include/graph.hpp" "$TMP/include/graph.hpp"
python3 - "$TMP/include/graph.hpp" <<'PY'
from pathlib import Path
import sys
p=Path(sys.argv[1]); source=p.read_text()
needle='''            if (neighbor == end) {
                throw Error(ErrorKind::WeightOverflow,
                            "every shortest-path route sum overflows");
            }'''
mutant='''            if (neighbor == end) {
                continue;
            }'''
if needle not in source: raise SystemExit('overflow classification mutation did not apply')
p.write_text(source.replace(needle,mutant,1))
PY
${CXX:-g++} -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" "$SELF/verification/shortest_path_overflow_consumer/consumer.cpp" -o "$TMP/mutant"
if "$TMP/mutant"; then echo 'missing-overflow-classification mutant survived' >&2; exit 1; fi
echo 'missing-overflow-classification mutant rejected'
