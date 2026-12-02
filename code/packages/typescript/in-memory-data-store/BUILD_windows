npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../hash-map && npm ci --quiet
cd ../hash-set && npm ci --quiet
cd ../heap && npm ci --quiet && npm run build --silent
cd ../hyperloglog && npm ci --quiet
cd ../in-memory-data-store-engine && npm ci --quiet
cd ../in-memory-data-store-protocol && npm ci --quiet
cd ../resp-protocol && npm ci --quiet
cd ../skip-list && npm ci --quiet
npm ci --quiet
npx vitest run --coverage
