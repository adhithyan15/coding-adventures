npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../compiler-ir && npm ci --quiet
cd ../jvm-class-file && npm ci --quiet
npm ci --quiet
npx vitest run --coverage
