#!/usr/bin/env bash
# Verify that machine-code back-end output runs on the in-repo simulators
# (LANG109 NJ19 and NJ22).
#
#   1. check the table code/specs/iir-sim-targets.json;
#   2. run every execution test it lists.
#
# Run it locally, or from a main-branch job.  It is deliberately NOT a per-PR
# check.
#
# Usage:  code/scripts/iir-sim-verify.sh [--table-only]
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
checker="$root/code/scripts/iir_sim_targets.py"

case "${1:-}" in
  "") ;;
  --table-only) exec python3 "$checker" --root "$root" ;;
  *) echo "usage: $0 [--table-only]" >&2; exit 2 ;;
esac

python3 "$checker" --root "$root"
# Capture first: a failing checker inside a process substitution would be lost.
tests="$(python3 "$checker" --root "$root" --list-tests)"
cd "$root/code/packages/rust"
while read -r package test; do
  echo "== cargo test -p $package --test $test"
  cargo test --locked --quiet -p "$package" --test "$test" </dev/null
done <<<"$tests"
echo "iir-sim-verify: all listed execution tests passed"
