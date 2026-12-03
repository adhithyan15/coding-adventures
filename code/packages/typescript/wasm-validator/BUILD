# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../wasm-leb128 && npm ci --quiet && npm run build --silent
cd ../wasm-types && npm ci --quiet && npm run build --silent
cd ../wasm-opcodes && npm ci --quiet && npm run build --silent
cd ../wasm-module-parser && npm ci --quiet && npm run build --silent
npm ci --quiet
npm run build
npm test
