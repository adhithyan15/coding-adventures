npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../pixel-container && npm ci --quiet
cd ../paint-instructions && npm ci --quiet
cd ../paint-vm && npm ci --quiet
cd ../paint-vm-svg && npm ci --quiet
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../gf256 && npm ci --quiet
cd ../reed-solomon && npm ci --quiet
cd ../barcode-2d && npm ci --quiet
npm ci --quiet
npx vitest run --coverage
