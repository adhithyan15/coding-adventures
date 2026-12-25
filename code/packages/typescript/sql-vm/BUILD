# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../sql-lexer && npm ci --quiet
cd ../sql-parser && npm ci --quiet
cd ../lexer && npm ci --quiet
cd ../grammar-tools && npm ci --quiet
cd ../parser && npm ci --quiet
cd ../directed-graph && npm ci --quiet
cd ../cli-builder && npm ci --quiet
cd ../state-machine && npm ci --quiet
cd ../sql-planner && npm ci --quiet
cd ../sql-optimizer && npm ci --quiet
cd ../sql-codegen && npm ci --quiet
npm ci --quiet
npm run build
npm test
