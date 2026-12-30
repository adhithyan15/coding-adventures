# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../directed-graph --quiet
npm run build --prefix ../directed-graph
npm ci --prefix ../state-machine --quiet
npm run build --prefix ../state-machine
npm ci --prefix ../cli-builder --quiet
npm ci --quiet
npm run build
npm test
