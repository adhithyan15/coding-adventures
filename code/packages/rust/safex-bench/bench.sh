#!/bin/sh
# The whole evaluation in one command:
#
#   sh bench.sh full  OUT_DIR    final numbers; only on a quiet machine
#   sh bench.sh smoke OUT_DIR    a few minutes; checks the harness only
#
# CORPORA defaults to ~/src/safex-corpora. FEATURES defaults to pcre2,re2
# (both installed with Homebrew). OUT_DIR must be outside every git repository: it
# holds corpus patterns (candidates.jsonl) beside the results.
set -eu

[ $# -eq 2 ] || { echo "usage: sh bench.sh full|smoke OUT_DIR" >&2; exit 2; }
case "$1" in full | smoke) ;; *) echo "mode is full or smoke" >&2; exit 2 ;; esac
mode=$1
mkdir -p "$2"
out=$(cd "$2" && pwd -P)
here=$(cd "$(dirname "$0")" && pwd -P)
# Any work tree, not just this one: another worktree of the same repository
# would let `git add` pick up raw third-party patterns.
if git -C "$out" rev-parse --git-dir >/dev/null 2>&1; then
    echo "OUT_DIR must be outside any git repository" >&2
    exit 2
fi

python3 -I "$here/tools/extract.py" "${CORPORA:-$HOME/src/safex-corpora}" "$out/candidates.jsonl"
cd "$here"
cargo run --release --locked -p safex-bench --features "${FEATURES:-pcre2,re2}" -- \
    run "--$mode" --candidates "$out/candidates.jsonl" --out "$out"
