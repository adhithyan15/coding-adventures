# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
(cd ../matrix && npm ci --quiet)
npm ci --quiet
npm run build
npm test
