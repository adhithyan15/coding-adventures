npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../directed-graph && npm ci --silent
cd ../document-ast && npm ci --silent
cd ../document-ast-to-html && npm ci --silent
cd ../state-machine && npm ci --silent
cd ../gfm-parser && npm ci --silent
npm ci --silent && node node_modules/vitest/vitest.mjs run --coverage
