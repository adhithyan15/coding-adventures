npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
(cd ../../../packages/typescript/feature-normalization && npm ci --quiet)
(cd ../../../packages/typescript/single-layer-network && npm ci --quiet)
npm ci --quiet
npx vitest run
