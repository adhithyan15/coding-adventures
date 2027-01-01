# build-tool: deps=typescript/cli-builder,typescript/test-bootstrap
npm ci --prefix ../directed-graph --silent
npm run build --prefix ../directed-graph
npm ci --prefix ../state-machine --silent
npm run build --prefix ../state-machine
npm ci --prefix ../cli-builder --silent
npm run build --prefix ../cli-builder
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --silent
npm run build
npm test
