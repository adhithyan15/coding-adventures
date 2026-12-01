cd ../transistors && npm ci --quiet
cd ../cache && npm ci --quiet
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../logic-gates && npm ci --quiet && cd ../arithmetic && npm ci --quiet && cd ../fp-arithmetic && npm ci --quiet && cd ../clock && npm ci --quiet && cd ../gpu-core && npm ci --quiet && cd ../parallel-execution-engine && npm ci --quiet && cd ../compute-unit && npm ci --quiet && cd ../device-simulator && npm ci --quiet && cd ../compute-runtime && npm ci --quiet && cd ../vendor-api-simulators && npm ci --quiet && cd ../blas-library && npm ci && npx vitest run --coverage
