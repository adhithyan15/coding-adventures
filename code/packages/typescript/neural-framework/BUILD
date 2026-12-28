# build-tool: deps=typescript/test-bootstrap,typescript/matrix-rust-napi
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
# matrix's own lock installs its dependency-free addon shim without building it.
# Reference training uses native Matrix arithmetic and never loads the addon.
# matrix's compiled (CommonJS) entry is built because Node's native runner
# cannot load matrix's TypeScript source entry (it uses __dirname).
(cd ../matrix-rust-napi && npm ci --ignore-scripts)
(cd ../matrix && npm ci --ignore-scripts && npm run build)
npm ci --ignore-scripts
npm run build
npm run test:coverage
npm run example
