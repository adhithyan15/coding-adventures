# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../document-ast && npm ci --quiet
cd ../forme-doc-heading-anchors && npm ci --quiet
npm ci --silent
npm run build
npm test
