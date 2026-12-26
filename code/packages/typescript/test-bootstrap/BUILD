#!/usr/bin/env bash
# needs-toolchain: python
set -euo pipefail
npm ci --quiet
# The compile list in tsconfig.json is written by hand: an unlisted or missing
# src/ file fails here, before anything is compiled.
python3 ../../../scripts/check_source_list.py .
npx tsc
# tests/dom.test.ts tests/create-expect.test.ts runs --dom against the sibling, by its path (BR05 §7).
npm ci --prefix ../dom-env --quiet
npm run build --prefix ../dom-env
npx tsc --noEmit --strict --target ES2022 --module Node16 --moduleResolution Node16 --skipLibCheck tests/matcher-constructors.types.ts
# Every src/ file must reach 95% of lines and of branches on its own; the gate
# reads the lcov report that this same run writes.
node --experimental-strip-types --test --experimental-test-coverage --test-reporter=spec --test-reporter-destination=stdout --test-reporter=lcov --test-reporter-destination=dist/coverage.lcov tests/matchers.test.ts tests/conformance.test.ts tests/sabotage.test.ts tests/cli.test.ts tests/pbt.test.ts tests/fuzz.test.ts tests/warrant.test.ts tests/sat.test.ts tests/parity.test.ts tests/frozen.test.ts tests/never-pass.test.ts tests/host-free.test.ts tests/tap-out.test.ts tests/strict-equal.test.ts tests/runner.test.ts tests/edges.test.ts tests/sabotage-host.test.ts tests/coverage-gate.test.ts tests/equality-limits.test.ts tests/dom.test.ts tests/create-expect.test.ts
node tests/coverage_gate.mjs dist/coverage.lcov
node bin/cli.mjs --help >/dev/null
node bin/cli.mjs --version >/dev/null
node bin/cli.mjs --self-corpus
# Sabotage check (TF01 §6): the shared checker (WD-HARN1c) runs the sabotaged harness with no
# shell and passes only on a non-zero exit, one well-formed TAP plan and a real `not ok`.
python3 ../../../scripts/warrant_negctl.py -- node bin/cli.mjs --sabotage always-pass
