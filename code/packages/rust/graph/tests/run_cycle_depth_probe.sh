#!/usr/bin/env bash
set -euo pipefail
old_ref=${1:?usage: run_cycle_depth_probe.sh <old source ref>}
rustc=${RUSTC:?set RUSTC to task-local compiler}
repo=$(git rev-parse --show-toplevel)
package=code/packages/rust/graph
old_blob=$(git rev-parse "$old_ref:$package/src/algorithms.rs")
[[ $old_blob == e9ee4ef3a8caf2cc58c0cab986af2c6b6c56c258 ]] || {
  echo "unexpected old algorithm blob $old_blob" >&2; exit 2;
}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for side in old new; do
  mkdir -p "$tmp/$side/src"
  cp "$repo/$package/src/lib.rs" "$repo/$package/src/graph.rs" "$tmp/$side/src/"
  if [[ $side == old ]]; then
    git show "$old_ref:$package/src/algorithms.rs" > "$tmp/$side/src/algorithms.rs"
  else
    cp "$repo/$package/src/algorithms.rs" "$tmp/$side/src/algorithms.rs"
  fi
  "$rustc" --edition=2021 --crate-name graph --crate-type rlib \
    "$tmp/$side/src/lib.rs" -o "$tmp/$side/libgraph.rlib"
  "$rustc" --edition=2021 --crate-name cycle_depth_probe "$repo/$package/tests/cycle_depth_probe.rs.txt" \
    --extern "graph=$tmp/$side/libgraph.rlib" -o "$tmp/$side/probe"
done
ulimit -c 0
set +e
(ulimit -s 256; "$tmp/old/probe") >/dev/null 2>"$tmp/old.err"
old_status=$?
(ulimit -s 256; "$tmp/new/probe") >"$tmp/new.out" 2>"$tmp/new.err"
new_status=$?
set -e
printf 'old_exit=%s new_exit=%s\n' "$old_status" "$new_status"
cat "$tmp/new.out"
if [[ $old_status -eq 0 || $new_status -ne 0 ]]; then
  cat "$tmp/old.err" "$tmp/new.err" >&2
  exit 1
fi
