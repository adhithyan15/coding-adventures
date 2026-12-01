npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../simulator-protocol && npm ci --quiet
npm ci --quiet
npx vitest run --coverage
