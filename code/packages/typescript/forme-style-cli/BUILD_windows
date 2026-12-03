# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../document-ast && npm ci --silent
cd ../forme-types && npm ci --silent
cd ../forme-style-ir && npm ci --silent
cd ../forme-style-theme && npm ci --silent
cd ../forme-style-to-css && npm ci --silent
cd ../forme-style-to-latex && npm ci --silent
cd ../forme-style-to-terminal && npm ci --silent
cd ../forme-style-orchestrator && npm ci --silent
npm ci --silent
npm run build
npm test
