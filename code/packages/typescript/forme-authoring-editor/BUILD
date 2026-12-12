npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
(cd ../document-ast && npm ci --quiet)
(cd ../forme-authoring-core && npm ci --quiet)
npm ci --quiet
npm run build
npm run test:coverage
