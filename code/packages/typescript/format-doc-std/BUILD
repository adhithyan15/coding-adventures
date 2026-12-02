npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../format-doc && npm ci --include=dev --silent
npm ci --include=dev --silent
npx tsc --noEmit
npx vitest run --coverage
