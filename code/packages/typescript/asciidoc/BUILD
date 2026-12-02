npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../document-ast && npm ci --silent && cd ../document-ast-to-html && npm ci --silent && cd ../asciidoc-parser && npm ci --silent && cd ../asciidoc && npm ci && npx vitest run --coverage
