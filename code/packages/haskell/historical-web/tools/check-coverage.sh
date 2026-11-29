#!/usr/bin/env bash
set -euo pipefail

spec_bin="$(cabal list-bin historical-web:test:spec)"
if [ -z "$spec_bin" ] || [ ! -x "$spec_bin" ]; then
  echo "coverage gate: active historical-web spec executable was not resolved" >&2
  exit 1
fi

exe_dir="$(dirname "$spec_bin")"
component_root="$(dirname "$(dirname "$exe_dir")")"
package_root="$(dirname "$(dirname "$component_root")")"
package_component="$(basename "$package_root")"
test_tix="$component_root/hpc/vanilla/tix/spec/spec.tix"
hpc_dir="$package_root/hpc/vanilla/mix/$package_component"
mix_file="$hpc_dir/$package_component-inplace/HistoricalWeb.mix"
if [ ! -f "$test_tix" ]; then
  echo "coverage gate: active historical-web spec TIX file was not produced at $test_tix" >&2
  exit 1
fi
if [ ! -f "$mix_file" ]; then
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
