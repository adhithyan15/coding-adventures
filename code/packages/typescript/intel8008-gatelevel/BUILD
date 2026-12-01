npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../transistors && npm ci --silent
cd ../logic-gates && npm ci --silent
cd ../arithmetic && npm ci --silent
cd ../intel8008-simulator && npm ci --silent
cd ../intel8008-gatelevel && npm ci --quiet
npx vitest run --coverage
