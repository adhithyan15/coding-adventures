# build-tool: deps=typescript/test-bootstrap,typescript/lattice-transpiler
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../directed-graph --silent
npm ci --prefix ../state-machine --silent
npm ci --prefix ../cli-builder --silent
npm ci --prefix ../grammar-tools --silent
npm ci --prefix ../lexer --silent
npm ci --prefix ../parser --silent
npm ci --prefix ../lattice-lexer --silent
npm ci --prefix ../lattice-parser --silent
npm ci --prefix ../lattice-ast-to-css --silent
npm ci --prefix ../lattice-transpiler --silent
npm ci --silent
npm run build
npm test
