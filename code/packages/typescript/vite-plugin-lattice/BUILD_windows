# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../directed-graph && npm ci --quiet && npm run build
cd ../cli-builder && npm ci --quiet
cd ../grammar-tools && npm ci --quiet
cd ../lexer && npm ci --quiet
cd ../state-machine && npm ci --quiet
cd ../parser && npm ci --quiet
cd ../lattice-lexer && npm ci --quiet
cd ../lattice-parser && npm ci --quiet
cd ../lattice-ast-to-css && npm ci --quiet
cd ../lattice-transpiler && npm ci --quiet
cd ../vite-plugin-lattice && npm ci --quiet
npm test
