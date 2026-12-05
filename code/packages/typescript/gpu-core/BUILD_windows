# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../fp-arithmetic --quiet
npm ci --quiet
npm run build
npm test
