#!/bin/sh
# The whole evaluation in one command:
#
#   sh bench.sh full  OUT_DIR    final numbers; only on a quiet machine
#   sh bench.sh smoke OUT_DIR    a few minutes; checks the harness only
#
# CORPORA defaults to ~/src/safex-corpora. FEATURES defaults to pcre2,re2
# (both installed with Homebrew). OUT_DIR must be outside every git repository: it
# holds corpus patterns (candidates.jsonl) beside the results. "In a repository"
# means that it or any parent holds a `.git` entry. git itself is not asked:
# every way git can fail would read as "not a repository".
set -eu

refuse() { echo "$1" >&2; exit 2; }

# Succeeds only if neither the directory $1 nor any physical parent of it, up
# to /, holds a `.git` entry (directory, file or symlink, dangling or not).
# A directory it cannot enter fails too.
outside_git() (
    CDPATH= cd -P -- "$1" 2>/dev/null || exit 1
    while :; do
        if [ -e .git ] || [ -L .git ]; then exit 1; fi
        if [ . -ef / ]; then exit 0; fi
        CDPATH= cd -P .. 2>/dev/null || exit 1
    done
)

[ $# -eq 2 ] || { echo "usage: sh bench.sh full|smoke OUT_DIR" >&2; exit 2; }
case "$1" in full | smoke) ;; *) echo "mode is full or smoke" >&2; exit 2 ;; esac
mode=$1
nl='
'
case $2 in
    '') refuse "OUT_DIR is empty" ;;
    -*) refuse "OUT_DIR must not start with -" ;;
    *"$nl"*) refuse "OUT_DIR must not contain a newline" ;;
esac
# Check the nearest directory that already exists, so that a refused run
# creates nothing. A `..` in the part still to be made is refused: it could
# climb out of the checked directory and into another one.
probe=$2
case $probe in /*) ;; *) probe=./$probe ;; esac
while [ ! -d "$probe" ]; do
    name=$(basename -- "$probe")
    [ "$name" != .. ] || refuse "OUT_DIR has .. after a directory that does not exist"
    probe=$(dirname -- "$probe")
done
# Any work tree, not just this one: another worktree of the same repository
# would let `git add` pick up raw third-party patterns.
outside_git "$probe" || refuse "OUT_DIR must be outside any git repository"
mkdir -p -- "$2"
# Again, on the directory that will be written to.
outside_git "$2" || refuse "OUT_DIR must be outside any git repository"
out=$(CDPATH= cd -P -- "$2" && pwd -P)
[ "$out" -ef "$2" ] || refuse "OUT_DIR cannot be resolved"
# A link left in OUT_DIR would send the write somewhere unchecked: a result
# file that exists must be a regular file with no second name. If find fails it
# prints nothing, which refuses too.
for name in candidates.jsonl results.json report.md; do
    file=$out/$name
    [ -e "$file" ] || [ -L "$file" ] || continue
    [ -n "$(find "$file" -prune -type f -links 1)" ] ||
        refuse "OUT_DIR/$name is a link or not a plain file"
done
here=$(CDPATH= cd -P -- "$(dirname -- "$0")" && pwd -P)

python3 -I "$here/tools/extract.py" "${CORPORA:-$HOME/src/safex-corpora}" "$out/candidates.jsonl"
cd "$here"
cargo run --release --locked -p safex-bench --features "${FEATURES:-pcre2,re2}" -- \
    run "--$mode" --candidates "$out/candidates.jsonl" --out "$out"
