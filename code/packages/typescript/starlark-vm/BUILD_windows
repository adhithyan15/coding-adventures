# build-tool: deps=typescript/test-bootstrap,typescript/pbt
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../pbt --silent
npm run build --prefix ../pbt
cd ../virtual-machine && npm ci --silent
npm ci --silent
npm test
