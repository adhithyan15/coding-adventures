# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../directed-graph --quiet
npm ci --prefix ../cli-builder --quiet
npm ci --prefix ../grammar-tools --quiet
npm ci --prefix ../lexer --quiet
npm ci --prefix ../haskell-lexer --quiet
npm ci --prefix ../state-machine --quiet
npm ci --prefix ../parser --quiet
npm ci --quiet
npm run build
npm test
