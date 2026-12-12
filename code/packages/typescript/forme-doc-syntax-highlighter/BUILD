# build-tool: deps=typescript/document-ast,typescript/lexer,typescript/json-lexer,typescript/typescript-lexer,typescript/lattice-lexer
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../document-ast && npm ci --quiet
cd ../directed-graph && npm ci --quiet
cd ../state-machine && npm ci --quiet
cd ../cli-builder && npm ci --quiet
cd ../grammar-tools && npm ci --quiet
cd ../lexer && npm ci --quiet
cd ../json-lexer && npm ci --quiet
cd ../typescript-lexer && npm ci --quiet
cd ../lattice-lexer && npm ci --quiet
cd ../forme-doc-syntax-highlighter && npm ci --silent && npm run build && npm test
