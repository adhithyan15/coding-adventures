npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../directed-graph && npm ci --silent
cd ../cli-builder && npm ci --silent
cd ../grammar-tools && npm ci --silent
cd ../lexer && npm ci --silent
cd ../state-machine && npm ci --silent
cd ../toml-lexer && npm ci --silent
cd ../parser && npm ci --silent
cd ../toml-parser && npm ci --silent
cd ../document-ast && npm ci --silent
cd ../forme-types && npm ci --silent
cd ../forme-errors && npm ci --silent
cd ../forme-capability && npm ci --silent
cd ../forme-stage && npm ci --silent
npm ci --silent && npx vitest run --coverage
