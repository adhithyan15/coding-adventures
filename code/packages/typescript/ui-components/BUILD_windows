npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../pixel-container && npm ci --silent
cd ../paint-instructions && npm ci --silent
cd ../paint-vm && npm ci --silent
cd ../paint-vm-canvas && npm ci --silent
npm ci
node node_modules/vitest/vitest.mjs run
