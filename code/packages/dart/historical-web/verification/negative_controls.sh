#!/usr/bin/env bash
# Prove both the assertion runner and the native coverage threshold fail closed.
set -euo pipefail

package_dir="$(cd "$(dirname "$0")/.." && pwd)"
control_file="$package_dir/test/negative_control_test.dart"
coverage_file="$package_dir/coverage/lcov.info"
cleanup() {
  rm -f "$control_file"
}
trap cleanup EXIT

cat > "$control_file" <<'DART'
import 'package:test/test.dart';

void main() {
  test('deliberately failing assertion control', () {
    expect(1, 2, reason: 'negative control must fail');
  });
}
DART

set +e
(cd "$package_dir" && dart test test/negative_control_test.dart)
assertion_status=$?
set -e
if [[ "$assertion_status" -eq 0 ]]; then
  echo "assertion negative control unexpectedly passed" >&2
  exit 1
fi
echo "assertion negative control exited $assertion_status as expected"
rm -f "$control_file"

rm -f "$coverage_file"
set +e
(cd "$package_dir" && dart run coverage:test_with_coverage \
    --fail-under=100)
coverage_status=$?
set -e
if [[ "$coverage_status" -eq 0 ]]; then
  echo "100% coverage negative control unexpectedly passed" >&2
  exit 1
fi
echo "100% coverage control exited $coverage_status as expected"
if [[ ! -s "$coverage_file" ]]; then
  echo "coverage control did not produce a fresh lcov.info" >&2
  exit 1
fi
