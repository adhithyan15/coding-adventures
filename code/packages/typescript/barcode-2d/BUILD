npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../pixel-container && npm ci --quiet
cd ../paint-instructions && npm ci --quiet
npm ci --quiet
npx vitest run --coverage
