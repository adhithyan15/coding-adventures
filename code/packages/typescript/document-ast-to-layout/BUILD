npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../document-ast && npm ci --quiet
cd ../layout-ir && npm ci --quiet && npm run build --silent
npm ci --quiet
npm run build
npm test
