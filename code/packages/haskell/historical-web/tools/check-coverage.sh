#!/usr/bin/env bash
set -euo pipefail

test_tix="$(find dist-newstyle/build -type f -path '*/historical-web-0.1.0/t/spec/hpc/vanilla/tix/spec/spec.tix' -print -quit)"
if [ -z "$test_tix" ]; then
  echo "coverage gate: historical-web spec TIX file was not produced" >&2
  exit 1
fi

component_root="${test_tix%/t/spec/hpc/vanilla/tix/spec/spec.tix}"
hpc_dir="$component_root/hpc/vanilla/mix/historical-web-0.1.0"
if [ ! -f "$hpc_dir/historical-web-0.1.0-inplace/HistoricalWeb.mix" ]; then
  echo "coverage gate: HistoricalWeb MIX file not found under $hpc_dir" >&2
  exit 1
fi

# The simple module selector is intentional: HPC rejects slash-qualified
# --include values, which can otherwise print a vacuous 0/0 report.
report="$(hpc report --hpcdir="$hpc_dir" --include=HistoricalWeb "$test_tix")"
line="$(printf '%s\n' "$report" | sed -nE 's/^[[:space:]]*([0-9]+% expressions used \([0-9]+\/[0-9]+\)).*/\1/p' | head -n 1)"
if [ -z "$line" ]; then
  echo "coverage gate: HPC did not report production expressions" >&2
  exit 1
fi
read -r used total < <(printf '%s\n' "$line" | sed -E 's/.*\(([0-9]+)\/([0-9]+)\).*/\1 \2/')
if [ "$total" -eq 0 ] || [ "$((used * 100))" -lt "$((total * 95))" ]; then
  echo "coverage gate: expected at least 95% HistoricalWeb expression coverage; $line" >&2
  exit 1
fi
printf 'coverage gate: %s\n' "$line"
