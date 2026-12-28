#!/usr/bin/env bash
# needs-toolchain: python
set -euo pipefail
# Installed leaf-to-root: the test library, then cli-builder's own dependencies,
# then cli-builder, then this package.  cli-builder and state-machine are loaded
# from source.  test-bootstrap is compiled, and so is directed-graph: its
# `exports` sends a plain Node import to dist/.
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../directed-graph --silent
npm run build --prefix ../directed-graph
npm ci --prefix ../state-machine --silent
npm ci --prefix ../cli-builder --silent
npm ci --silent
# The source list in tsconfig.json must match src/ exactly.
python3 ../../../scripts/check_source_list.py .
npm run build
# The tests are judged by node:test and node:assert, not by the library the
# command under test runs.
node --experimental-strip-types --import ./bin/resolve-ts.mjs --experimental-test-coverage --test-reporter=spec --test-reporter-destination=stdout --test-reporter=lcov --test-reporter-destination=dist/coverage.lcov --test tests/cli.test.ts tests/host.test.ts tests/e2e.test.ts
# Every src/ file reaches 95% of lines and of branches on its own.
node ../test-bootstrap/tests/coverage_gate.mjs dist/coverage.lcov
# Test files always follow `--`, so a file named like a flag stays a file.
node bin/cli.mjs -- tests/fixtures/passing.ts >/dev/null
node bin/cli.mjs --help >/dev/null
node bin/cli.mjs --version >/dev/null
node bin/cli.mjs --self-corpus >/dev/null
# Sabotage check (TF01 section 6) through the command itself.
python3 ../../../scripts/warrant_negctl.py -- node bin/cli.mjs --sabotage always-pass
