# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../transistors --silent
npm ci --prefix ../logic-gates --silent
npm ci --prefix ../arithmetic --silent
npm ci --prefix ../intel8008-simulator --silent
npm ci --silent
npm run build
npm test
