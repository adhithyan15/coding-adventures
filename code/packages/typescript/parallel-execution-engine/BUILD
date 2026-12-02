# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../fp-arithmetic --silent
npm ci --prefix ../gpu-core --silent
npm ci --silent
npm run build
npm test
