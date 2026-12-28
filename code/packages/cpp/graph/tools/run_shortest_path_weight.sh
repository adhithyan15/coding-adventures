#!/bin/sh
set -e
SELF=$(cd "$(dirname "$0")/.." && pwd)
d="$SELF"
while [ "$d" != "/" ] && [ ! -d "$d/code/packages/c/iso-harness" ]; do d=$(dirname "$d"); done
HARNESS="$d/code/packages/c/iso-harness"
ISO_INCLUDE="include $HARNESS/include"; export ISO_INCLUDE
. "$HARNESS/lib/iso-lib.sh"
cd "$SELF"
iso_build_and_run cpp graph-shortest-path-weight-tests tests/shortest_path_weight_test.cpp
