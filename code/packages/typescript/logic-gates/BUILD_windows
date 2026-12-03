npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../transistors && npm ci --quiet
npm ci --quiet
npx --no-install tsc --noEmit
npx vitest run --coverage
