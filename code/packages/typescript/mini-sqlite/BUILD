# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../sql-lexer --silent
npm ci --prefix ../sql-parser --silent
npm ci --prefix ../lexer --silent
npm ci --prefix ../grammar-tools --silent
npm ci --prefix ../parser --silent
npm ci --prefix ../directed-graph --silent
npm ci --prefix ../cli-builder --silent
npm ci --prefix ../state-machine --silent
npm ci --prefix ../sql-planner --silent
npm ci --prefix ../sql-optimizer --silent
npm ci --prefix ../sql-codegen --silent
npm ci --prefix ../sql-vm --silent
npm ci --silent
npm test
