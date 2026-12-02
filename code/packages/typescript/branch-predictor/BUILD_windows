npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../directed-graph && npm ci --quiet
cd ../state-machine && npm ci --quiet && cd ../branch-predictor
npm ci --quiet
npx vitest run --coverage
