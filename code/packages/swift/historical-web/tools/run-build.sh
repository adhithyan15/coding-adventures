#!/usr/bin/env bash
set -euo pipefail

if command -v xcrun >/dev/null 2>&1; then
  swift_cmd=(xcrun swift)
else
  swift_cmd=(swift)
fi

old_coverage_path="$("${swift_cmd[@]}" test --show-codecov-path --enable-code-coverage)"
if [[ -z "$old_coverage_path" ]]; then
  echo "build: SwiftPM did not report its current coverage path" >&2
  exit 1
fi
rm -f "$old_coverage_path"

"${swift_cmd[@]}" test --package-path ../test-bootstrap
"${swift_cmd[@]}" test --enable-code-coverage
"${swift_cmd[@]}" test --show-codecov-path --enable-code-coverage > .build/hweb-codecov-path.txt
"${swift_cmd[@]}" tools/check-coverage.swift .build/hweb-codecov-path.txt
"${swift_cmd[@]}" tools/check-coverage.swift --negative-control .build/hweb-codecov-path.txt
