npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../document-ast && npm ci --silent
cd ../forme-types && npm ci --silent && npm run build
cd ../forme-errors && npm ci --silent && npm run build
cd ../forme-capability && npm ci --silent
cd ../forme-stage && npm ci --silent && npm run build
cd ../forme-plugin-runner-ts && npm ci --silent && npm run build && node node_modules/vitest/vitest.mjs run --coverage
