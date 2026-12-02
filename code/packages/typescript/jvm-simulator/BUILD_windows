# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../simulator-protocol --silent
npm run build --prefix ../simulator-protocol
npm ci --silent
npm run build
npm test
