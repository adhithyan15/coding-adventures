npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../gf256 && npm ci --silent
cd ../aes && npm ci --silent
npm ci --silent
npx vitest run --coverage
