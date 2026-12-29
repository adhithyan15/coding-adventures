npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../directed-graph && npm ci --silent
cd ../cli-builder && npm ci --silent
cd ../grammar-tools && npm ci --silent
cd ../lexer && npm ci --silent
cd ../virtual-machine && npm ci --silent
cd ../starlark-lexer && npm ci --silent
cd ../starlark-vm && npm ci --silent
cd ../state-machine && npm ci --silent
cd ../parser && npm ci --silent
cd ../bytecode-compiler && npm ci --silent
cd ../starlark-parser && npm ci --silent
cd ../starlark-ast-to-bytecode-compiler && npm ci --silent
npm ci --silent
node node_modules/vitest/vitest.mjs run --coverage
