npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../forme-deploy-runner-core && npm ci --silent
npm ci --silent && npm run build && npx vitest run --coverage
