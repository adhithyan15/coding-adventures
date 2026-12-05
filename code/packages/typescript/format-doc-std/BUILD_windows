# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../format-doc && npm ci --silent
npm ci --silent
npm run build
npm test
