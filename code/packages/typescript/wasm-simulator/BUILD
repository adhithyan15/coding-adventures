# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../simulator-protocol && npm ci --quiet && npm run build --silent
npm ci --quiet
npm run build
npm test
