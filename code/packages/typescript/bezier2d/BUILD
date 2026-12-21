# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
(cd ../trig && npm ci --silent)
npm run build --prefix ../trig
(cd ../point2d && npm ci --silent)
npm run build --prefix ../point2d
npm ci --silent
npm run build
npm test
