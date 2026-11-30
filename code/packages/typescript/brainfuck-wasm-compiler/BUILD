npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../compiler-ir && npm ci --quiet
cd ../compiler-source-map && npm ci --quiet
cd ../directed-graph && npm ci --quiet
cd ../state-machine && npm ci --quiet
cd ../virtual-machine && npm ci --quiet
cd ../lexer && npm ci --quiet
cd ../cli-builder && npm ci --quiet
cd ../grammar-tools && npm ci --quiet
cd ../parser && npm ci --quiet
cd ../interpreter-ir && npm ci --quiet
cd ../vm-core && npm ci --quiet
cd ../codegen-core && npm ci --quiet
cd ../jit-core && npm ci --quiet
cd ../brainfuck && npm ci --quiet
cd ../brainfuck-ir-compiler && npm ci --quiet
cd ../ir-optimizer && npm ci --quiet
cd ../wasm-leb128 && npm ci --quiet
cd ../wasm-types && npm ci --quiet
cd ../wasm-opcodes && npm ci --quiet
cd ../wasm-module-parser && npm ci --quiet
cd ../wasm-validator && npm ci --quiet
cd ../virtual-machine && npm ci --quiet
cd ../wasm-execution && npm ci --quiet
cd ../wasm-runtime && npm ci --quiet
cd ../wasm-module-encoder && npm ci --quiet
cd ../ir-to-wasm-compiler && npm ci --quiet
cd ../ir-to-wasm-validator && npm ci --quiet
npm ci --quiet
npx vitest run --coverage
