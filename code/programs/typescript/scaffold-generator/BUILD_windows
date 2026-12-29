npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
(cd ../../../packages/typescript/directed-graph && npm ci --silent && npm run build --silent)
(cd ../../../packages/typescript/state-machine && npm ci --silent && npm run build --silent)
(cd ../../../packages/typescript/cli-builder && npm ci --silent && npm run build --silent)
npm ci --quiet
npm test
