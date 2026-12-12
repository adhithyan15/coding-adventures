# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
(cd ../transistors && npm ci --silent)
(cd ../logic-gates && npm ci --silent)
(cd ../block-ram && npm ci --silent)
npm ci --silent
npm run build
npm test
