npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../dom-env --silent
npm run build --prefix ../dom-env
cd ../pixel-container && npm ci --silent
cd ../paint-instructions && npm ci --silent
cd ../paint-vm && npm ci --silent
cd ../paint-vm-canvas && npm ci --silent
npm ci
npm run test:coverage
