# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../layout-ir --silent
npm run build --prefix ../layout-ir
npm ci --silent
npm run build
npm test
