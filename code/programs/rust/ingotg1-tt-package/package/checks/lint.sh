#!/usr/bin/env bash
# Verilator lint with every warning on (-Wall).  The warnings it prints must be
# exactly the ones listed in checks/verilator-allowed.txt: a new warning fails,
# and so does a listed one that disappears (the list must be kept honest).
# Run from the repository root.
set -euo pipefail
allowed=checks/verilator-allowed.txt
out=$(mktemp)
trap 'rm -f "$out"' EXIT
verilator --version
# Verilator exits non-zero when there are warnings; the comparison below decides.
verilator --lint-only -Wall --top-module tt_um_adhithyan15_ingot_g1 \
  src/ingot_g1_core.v src/tt_um_adhithyan15_ingot_g1.v >"$out" 2>&1 || true
if grep -q '^%Error-' "$out"; then
  cat "$out"
  echo "lint: Verilator reported an error"
  exit 1
fi
# "%Warning-CODE: file:line:col: text: 'signal'" -> "CODE file 'signal'"
got=$(sed -n -E "s/^%Warning-([A-Z0-9_]+): ([^:]+):[0-9]+:[0-9]+: .*('[^']*')\$/\1 \2 \3/p" "$out" | sort)
want=$(grep -v -E '^(#|$)' "$allowed" | sort)
n_got=$(grep -c '^%Warning-' "$out" || true)
n_parsed=$(printf '%s' "$got" | grep -c . || true)
if [ "$n_got" != "$n_parsed" ]; then
  cat "$out"
  echo "lint: a warning was not in the expected form; read it above"
  exit 1
fi
if [ "$got" != "$want" ]; then
  cat "$out"
  echo "lint: warnings differ from $allowed"
  diff <(printf '%s\n' "$want") <(printf '%s\n' "$got") || true
  exit 1
fi
echo "lint: ok ($n_got allowed warnings)"
