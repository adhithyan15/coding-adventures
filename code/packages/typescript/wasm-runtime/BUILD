npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../wasm-leb128 && npm ci --quiet
cd ../wasm-types && npm ci --quiet
cd ../wasm-opcodes && npm ci --quiet
cd ../wasm-module-parser && npm ci --quiet
cd ../wasm-validator && npm ci --quiet
cd ../virtual-machine && npm ci --quiet
cd ../wasm-execution && npm ci --quiet
npm ci --quiet
npx vitest run --coverage
