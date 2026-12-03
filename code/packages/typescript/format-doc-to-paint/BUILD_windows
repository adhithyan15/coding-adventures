# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../pixel-container && npm ci --silent
cd ../paint-instructions && npm ci --silent
cd ../paint-vm && npm ci --silent
cd ../paint-vm-ascii && npm ci --silent
cd ../format-doc && npm ci --silent
npm ci --silent
npm run build
npm test
