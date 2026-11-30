cd ../forme-capability && npm ci --silent
cd ../document-ast && npm ci --silent
cd ../forme-types && npm ci --silent && npm run build
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../blake2b && npm ci --silent
cd ../sha512 && npm ci --silent
cd ../ed25519 && npm ci --silent
npm ci --silent && npx vitest run --coverage
