# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../compiler-ir --silent
npm run build --prefix ../compiler-ir
npm ci --prefix ../compiler-source-map --silent
npm ci --prefix ../directed-graph --silent
npm ci --prefix ../state-machine --silent
npm ci --prefix ../virtual-machine --silent
npm ci --prefix ../lexer --silent
npm ci --prefix ../cli-builder --silent
npm ci --prefix ../grammar-tools --silent
npm ci --prefix ../parser --silent
npm ci --prefix ../interpreter-ir --silent
npm ci --prefix ../vm-core --silent
npm ci --prefix ../codegen-core --silent
npm ci --prefix ../jit-core --silent
npm ci --prefix ../brainfuck --silent
npm ci --prefix ../brainfuck-ir-compiler --silent
npm ci --prefix ../wasm-leb128 --silent
npm run build --prefix ../wasm-leb128
npm ci --prefix ../wasm-types --silent
npm run build --prefix ../wasm-types
npm ci --prefix ../wasm-opcodes --silent
npm run build --prefix ../wasm-opcodes
npm ci --prefix ../ir-to-wasm-compiler --silent
npm ci --silent
npm run build
npm test
