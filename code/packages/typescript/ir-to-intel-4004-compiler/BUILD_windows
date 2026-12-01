npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../compiler-ir && npm ci --quiet
cd ../intel-4004-ir-validator && npm ci --quiet
npm ci --quiet
npx vitest run --coverage
