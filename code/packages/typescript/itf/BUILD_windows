# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../pixel-container --silent
npm ci --prefix ../paint-instructions --silent
npm ci --prefix ../barcode-layout-1d --silent
npm ci --silent
npm run build
npm test
