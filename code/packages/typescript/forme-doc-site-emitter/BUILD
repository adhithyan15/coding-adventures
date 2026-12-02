npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../forme-doc-search-tokenizer && npm ci --quiet
cd ../forme-doc-search-index-builder && npm ci --quiet
cd ../forme-doc-sidebar-builder && npm ci --quiet
cd ../forme-aot-page-bundle-emitter && npm ci --quiet
npm ci --silent && npx vitest run --coverage
