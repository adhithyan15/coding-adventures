cd ../forme-types && npm ci --silent
cd ../forme-errors && npm ci --silent
cd ../forme-capability && npm ci --silent
cd ../forme-stage && npm ci --silent
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../blake2b && npm ci --silent
cd ../forme-identity && npm ci --silent
cd ../document-ast && npm ci --silent
cd ../document-ast-to-html && npm ci --silent
cd ../directed-graph && npm ci --silent
cd ../state-machine && npm ci --silent
cd ../gfm-parser && npm ci --silent
npm ci --silent && npm run build && npx vitest run --coverage
