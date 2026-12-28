#!/usr/bin/env bash
# needs-toolchain: python
set -euo pipefail

npm ci --quiet
# The compile list in tsconfig.json is written by hand: an unlisted or missing
# src/ file fails here, before anything is compiled (KILN22: Kiln reads the
# list as the dependency's sources).
python3 ../../../scripts/check_source_list.py .
npx tsc

# A hung test fails the run instead of hanging CI: 120 s per test and per test
# file, over 10 times the slowest (#22723).
#
# Every src/ file must reach 95% of lines and of branches on its own; the gate
# reads the lcov report that this same run writes.
node --experimental-strip-types --test --test-timeout=120000 --experimental-test-coverage --test-reporter=spec --test-reporter-destination=stdout --test-reporter=lcov --test-reporter-destination=dist/coverage.lcov tests/fuzz.test.ts tests/edges.test.ts tests/coverage-gate.test.ts
node tests/coverage_gate.mjs dist/coverage.lcov
