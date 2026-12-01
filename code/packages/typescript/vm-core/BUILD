npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../interpreter-ir && npm ci --quiet
npm ci --quiet && npx vitest run --coverage
