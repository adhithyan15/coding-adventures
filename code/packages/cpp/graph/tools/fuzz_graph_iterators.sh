#!/bin/sh
# Optional Clang libFuzzer campaign with ASan/UBSan; each byte input exercises
# both adjacency-list and adjacency-matrix representations.
set -eu
SELF=$(cd "$(dirname "$0")/.." && pwd)
CXX=${CXX:-clang++}
if ! command -v "$CXX" >/dev/null 2>&1; then
    echo "C++ iterator fuzzing requires a Clang compiler with libFuzzer: $CXX" >&2
    exit 2
fi

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT HUP INT TERM
mkdir "$TMP/corpus"
printf '\000\000' > "$TMP/corpus/empty-and-isolated"
printf '\003\042\001\001' > "$TMP/corpus/four-node-path"
printf '\003\052\001\002' > "$TMP/corpus/four-node-cycle"
printf '\000\001' > "$TMP/corpus/self-loop"
printf '\007\002\002\001\110\200\000' > "$TMP/corpus/eight-node-path"
printf '\007\377\377\377\377\377' > "$TMP/corpus/eight-node-dense"

"$CXX" --version | head -n 1
"$CXX" -std=c++17 -pedantic-errors -Wall -Wextra -Werror -O1 -g \
    -fno-omit-frame-pointer -fsanitize=fuzzer,address,undefined \
    -I "$SELF/include" \
    "$SELF/verification/iterators_fuzz/fuzz_target.cpp" \
    -o "$TMP/graph-iterators-fuzz"

FUZZ_RUNS=${FUZZ_RUNS:-1000}
FUZZ_MAX_LEN=${FUZZ_MAX_LEN:-128}
FUZZ_SEED=${FUZZ_SEED:-20261129}
ASAN_OPTIONS=${ASAN_OPTIONS:-detect_leaks=0} \
    "$TMP/graph-iterators-fuzz" -runs="$FUZZ_RUNS" \
    -max_len="$FUZZ_MAX_LEN" -seed="$FUZZ_SEED" "$TMP/corpus"
