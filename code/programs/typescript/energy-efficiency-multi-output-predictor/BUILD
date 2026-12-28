# build-tool: deps=typescript/matrix-rust-napi
npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
(cd ../../../packages/typescript/matrix-rust-napi && npm ci --quiet)
(cd ../../../packages/typescript/matrix && npm ci --quiet)
(cd ../../../packages/typescript/feature-normalization && npm ci --quiet)
(cd ../../../packages/typescript/single-layer-network && npm ci --quiet)
npm ci --quiet
npm test
