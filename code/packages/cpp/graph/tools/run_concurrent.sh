#!/bin/sh
# Run strict C++17 synchronized-owner checks with every available ISO compiler.
set -e
SELF=$(cd "$(dirname "$0")/.." && pwd)
cd "$SELF"
d="$SELF"
while [ "$d" != "/" ] && [ ! -d "$d/code/packages/c/iso-harness" ]; do
    d=$(dirname "$d")
done
HARNESS="$d/code/packages/c/iso-harness"
if [ ! -f "$HARNESS/lib/iso-lib.sh" ]; then
    echo "iso-harness not found (searched upward from $SELF)" >&2
    exit 1
fi
ISO_INCLUDE="include $HARNESS/include"
export ISO_INCLUDE
ISO_LINK_ARGS="-pthread"
export ISO_LINK_ARGS
if [ "${CI:-}" = "true" ] && [ "$(uname)" = "Linux" ]; then
    ISO_REQUIRE="gcc clang"
    export ISO_REQUIRE
fi
. "$HARNESS/lib/iso-lib.sh"
iso_build_and_run cpp graph-concurrent-tests tests/concurrent_graph_test.cpp
