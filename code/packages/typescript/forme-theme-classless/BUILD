npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../document-ast && npm ci --silent
cd ../forme-types && npm ci --silent
cd ../forme-style-ir && npm ci --silent
npm ci --silent && npm run build --silent && npx vitest run --coverage
