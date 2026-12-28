# build-tool: deps=typescript/test-bootstrap,typescript/matrix-rust-napi
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
(cd ../matrix-rust-napi && npm ci --quiet)
(cd ../matrix && npm ci --quiet)
npm ci --quiet
npm run build
npm test
