npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../heap && npm ci --quiet && npm run build --silent
cd ../huffman-tree && npm ci --quiet && npm run build --silent
npm ci --quiet
npm run build --silent
npx vitest run --coverage
