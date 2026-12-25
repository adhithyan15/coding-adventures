#!/usr/bin/env bash
set -euo pipefail

npm ci --quiet
npx tsc

# Every src/ file must reach 95% of lines and of branches on its own; the gate
# reads the lcov report that this same run writes.
node --experimental-strip-types --test --experimental-test-coverage --test-reporter=spec --test-reporter-destination=stdout --test-reporter=lcov --test-reporter-destination=dist/coverage.lcov tests/fuzz.test.ts tests/edges.test.ts tests/coverage-gate.test.ts
node tests/coverage_gate.mjs dist/coverage.lcov
