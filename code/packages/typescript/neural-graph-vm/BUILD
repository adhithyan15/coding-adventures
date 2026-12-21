# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
(cd ../matrix && npm ci --quiet && npm run build --silent)
(cd ../multi-directed-graph && npm ci --quiet)
npm run build --prefix ../multi-directed-graph
(cd ../neural-network && npm ci --quiet)
npm run build --prefix ../neural-network
npm ci --quiet
npm test
