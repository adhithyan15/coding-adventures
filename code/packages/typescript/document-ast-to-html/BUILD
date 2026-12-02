npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../document-ast && npm ci --silent && cd ../document-ast-to-html && npm ci --silent && npx vitest run --coverage
