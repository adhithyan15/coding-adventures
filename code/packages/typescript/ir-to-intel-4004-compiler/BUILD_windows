# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../compiler-ir --silent
npm run build --prefix ../compiler-ir
npm ci --prefix ../intel-4004-ir-validator --silent
npm ci --silent
npm run build
npm test
