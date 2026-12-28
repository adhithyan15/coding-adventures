# build-tool: deps=typescript/test-bootstrap,typescript/matrix-rust-napi
npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
(cd ../../../packages/typescript/matrix-rust-napi && npm ci --quiet)
(cd ../../../packages/typescript/matrix && npm ci --quiet && npm run build --silent)
(cd ../../../packages/typescript/multi-directed-graph && npm ci --quiet)
npm run build --prefix ../../../packages/typescript/multi-directed-graph
(cd ../../../packages/typescript/neural-network && npm ci --quiet)
npm run build --prefix ../../../packages/typescript/neural-network
(cd ../../../packages/typescript/neural-graph-vm && npm ci --quiet)
(cd ../../../packages/typescript/single-layer-network && npm ci --quiet)
(cd ../../../packages/typescript/two-layer-network && npm ci --quiet)
npm ci --quiet
npm test
