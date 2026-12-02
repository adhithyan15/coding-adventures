npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
(cd ../pixel-container && npm ci --silent)
(cd ../lzss && npm ci --silent)
(cd ../zip && npm ci --silent)
npm ci --silent
npx vitest run --coverage
