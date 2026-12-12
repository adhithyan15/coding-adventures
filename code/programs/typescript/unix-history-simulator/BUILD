#!/usr/bin/env bash
set -euo pipefail

# The browser app consumes the TypeScript library, whose tests require the SAT
# solver and fuzz packages. Materialize the complete local file: dependency
# chain in leaf-to-root order before installing the program.
(cd ../../../packages/typescript/fuzz && npm ci --quiet)
(cd ../../../packages/typescript/sat-solver && npm ci --quiet)
(cd ../../../packages/typescript/sat-solver && npm run build)
(cd ../../../packages/typescript/unix-history-simulator && npm ci --quiet)
# The board machine uses CPU/RISC-V packages; the live staged view adds Core and its adapter.
(cd ../../../packages/typescript/transistors && npm ci --quiet)
(cd ../../../packages/typescript/test-bootstrap && npm ci --quiet && npm run build)
(cd ../../../packages/typescript/clock && npm ci --quiet)
(cd ../../../packages/typescript/cpu-pipeline && npm ci --quiet)
(cd ../../../packages/typescript/directed-graph && npm ci --quiet)
(cd ../../../packages/typescript/hazard-detection && npm ci --quiet)
(cd ../../../packages/typescript/logic-gates && npm ci --quiet)
(cd ../../../packages/typescript/arithmetic && npm ci --quiet)
(cd ../../../packages/typescript/state-machine && npm ci --quiet)
(cd ../../../packages/typescript/branch-predictor && npm ci --quiet)
(cd ../../../packages/typescript/cache && npm ci --quiet)
(cd ../../../packages/typescript/cpu-simulator && npm ci --quiet)
(cd ../../../packages/typescript/riscv-simulator && npm ci --quiet)
(cd ../../../packages/typescript/os-architecture-simulator && npm ci --quiet)
(cd ../../../packages/typescript/core && npm ci --quiet)
(cd ../../../packages/typescript/riscv-core-adapter && npm ci --quiet)
(cd ../../../packages/typescript/cpu-simulator && npm run build)
(cd ../../../packages/typescript/riscv-simulator && npm run build)
(cd ../../../packages/typescript/os-architecture-simulator && npm run build)
(cd ../../../packages/typescript/cpu-pipeline && npm run build && npm test)
(cd ../../../packages/typescript/core && npm run build && npm test)
(cd ../../../packages/typescript/riscv-core-adapter && npm run build && npm run test:coverage)
(cd ../../../packages/typescript/riscv-core-adapter && npx vitest run --root ../../../specs/fixtures/go-riscv-d05-v1/test-adapters/typescript --config "$PWD/vitest.config.ts" adapter.test.ts)
npm ci --quiet
npm run build
npm test
