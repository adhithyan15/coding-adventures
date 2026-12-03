npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../md5 && npm ci --silent
cd ../sha1 && npm ci --silent
npm ci --silent
npx vitest run --coverage
