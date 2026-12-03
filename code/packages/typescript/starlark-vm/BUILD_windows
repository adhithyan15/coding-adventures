npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../virtual-machine && npm ci --silent
npm ci --silent
npx vitest run --coverage
