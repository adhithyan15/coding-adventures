#!/usr/bin/env bash
# needs-toolchain: python
set -euo pipefail
npm ci --quiet
# The compile list in tsconfig.json is written by hand: an unlisted or missing
# src/ file fails here, before anything is compiled.
python3 ../../../scripts/check_source_list.py .
npx tsc
npx tsc --noEmit --strict --target ES2022 --module Node16 --moduleResolution Node16 --skipLibCheck tests/matcher-constructors.types.ts
# Every src/ file must reach 95% of lines and of branches on its own; the gate
# reads the lcov report that this same run writes.
node --experimental-strip-types --test --experimental-test-coverage --test-reporter=spec --test-reporter-destination=stdout --test-reporter=lcov --test-reporter-destination=dist/coverage.lcov tests/matchers.test.ts tests/conformance.test.ts tests/sabotage.test.ts tests/pbt.test.ts tests/fuzz.test.ts tests/warrant.test.ts tests/sat.test.ts tests/parity.test.ts tests/frozen.test.ts tests/never-pass.test.ts tests/host-free.test.ts tests/tap-out.test.ts tests/strict-equal.test.ts tests/runner.test.ts tests/edges.test.ts tests/sabotage-host.test.ts tests/coverage-gate.test.ts tests/equality-limits.test.ts
node tests/coverage_gate.mjs dist/coverage.lcov
# The self-corpus, and its sabotage check (TF01 §6): the shared checker
# (WD-HARN1c) runs the sabotaged harness with no shell and passes only on a
# non-zero exit, one well-formed TAP plan and a real `not ok`.  The command line
# lives in ../test-bootstrap-cli, which depends on this package.
node tests/self_corpus.mjs
python3 ../../../scripts/warrant_negctl.py -- node tests/self_corpus.mjs --sabotage always-pass
