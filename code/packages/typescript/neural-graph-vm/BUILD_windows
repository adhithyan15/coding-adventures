npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
(cd ../matrix && npm ci --quiet && npm run build --silent)
(cd ../multi-directed-graph && npm ci --quiet)
(cd ../neural-network && npm ci --quiet)
npm ci --quiet
npx vitest run --coverage
