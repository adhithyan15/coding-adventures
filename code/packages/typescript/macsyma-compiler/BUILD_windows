# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../directed-graph --silent
npm ci --prefix ../state-machine --silent
npm ci --prefix ../cli-builder --silent
npm ci --prefix ../grammar-tools --silent
npm ci --prefix ../lexer --silent
npm ci --prefix ../macsyma-lexer --silent
npm ci --prefix ../parser --silent
npm ci --prefix ../macsyma-parser --silent
npm ci --prefix ../symbolic-ir --silent
npm run build --prefix ../symbolic-ir
npm ci --silent
npm run build
npm test
