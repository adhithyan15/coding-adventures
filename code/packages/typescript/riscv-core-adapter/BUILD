cd ../transistors && npm ci --silent
cd ../logic-gates && npm ci --silent
cd ../arithmetic && npm ci --silent
cd ../directed-graph && npm ci --silent
cd ../state-machine && npm ci --silent
cd ../branch-predictor && npm ci --silent
cd ../cache && npm ci --silent
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../clock && npm ci --silent
cd ../cpu-pipeline && npm ci --silent
cd ../hazard-detection && npm ci --silent
cd ../cpu-simulator && npm ci --silent
cd ../riscv-simulator && npm ci --silent
cd ../core && npm ci --silent
cd ../riscv-core-adapter && npm ci --silent && npm run build && npm run test:coverage
npx vitest run --root ../../../specs/fixtures/go-riscv-d05-v1/test-adapters/typescript --config "$PWD/vitest.config.ts" adapter.test.ts
npx vitest run --root ../../../specs/fixtures/rv32i-topology-v1/test-adapters/typescript --config "$PWD/vitest.config.ts" adapter.test.ts
