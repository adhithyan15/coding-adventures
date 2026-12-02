npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../directed-graph && npm ci --silent
cd ../cli-builder && npm ci --silent
cd ../grammar-tools && npm ci --silent
cd ../state-machine && npm ci --silent
cd ../lexer && npm ci --silent
cd ../lattice-lexer && npm ci --silent
cd ../parser && npm ci --silent
cd ../lattice-parser && npm ci --silent
cd ../lattice-ast-to-css && npm ci --silent
cd ../lattice-transpiler && npm ci --silent
npx vitest run --coverage
