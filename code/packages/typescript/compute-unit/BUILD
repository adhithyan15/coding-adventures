# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../fp-arithmetic && npm ci --quiet
cd ../gpu-core && npm ci --quiet
cd ../parallel-execution-engine && npm ci --quiet
npm ci --quiet
npm run build
npm test
