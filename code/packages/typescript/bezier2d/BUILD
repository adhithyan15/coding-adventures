npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
(cd ../trig && npm ci --silent)
(cd ../point2d && npm ci --silent)
npm ci --silent
npx vitest run --coverage
