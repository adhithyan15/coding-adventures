#!/bin/sh
# Confirm copied-header consumers reject two temporary Euler API mutants.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/include"
cp "$SELF/include/graph.hpp" "$TMP/include/"
CXX=${CXX:-g++}
python3 - "$SELF/include/eulerian_trail.hpp" "$TMP/include/eulerian_trail.hpp" <<'PY'
from pathlib import Path
import sys
source = Path(sys.argv[1]).read_text()
# Mutant 1: report no trail even after a valid full traversal.
false_exists = source.replace("    return result;\n", "    return std::nullopt;\n")
if false_exists == source: raise SystemExit("false-existence mutation did not apply")
Path(sys.argv[2]).write_text(false_exists)
PY
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" \
    "$SELF/verification/eulerian_consumer/consumer.cpp" -o "$TMP/false-existence"
if "$TMP/false-existence"; then echo "false-existence mutant survived" >&2; exit 1; fi
python3 - "$SELF/include/eulerian_trail.hpp" "$TMP/include/eulerian_trail.hpp" <<'PY'
from pathlib import Path
import sys
source = Path(sys.argv[1]).read_text()
needle = "    std::reverse(reversed_route.begin(), reversed_route.end());"
mutant = source.replace(needle, "    if (!reversed_route.empty()) reversed_route.pop_back();\n" + needle)
if mutant == source: raise SystemExit("invalid-trail mutation did not apply")
Path(sys.argv[2]).write_text(mutant)
PY
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -I "$TMP/include" \
    "$SELF/verification/eulerian_consumer/consumer.cpp" -o "$TMP/invalid-trail"
if "$TMP/invalid-trail"; then echo "invalid-trail mutant survived" >&2; exit 1; fi
echo "false-existence and invalid-trail copied-header mutants rejected"
