npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../document-ast && npm ci --quiet
cd ../layout-ir && npm ci --quiet
npm ci --quiet
npx vitest run --coverage
