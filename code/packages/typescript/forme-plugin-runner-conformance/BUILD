# build-tool: deps=typescript/forme-plugin-runner-ts
(cd ../document-ast && npm ci --quiet)
(cd ../forme-types && npm ci --quiet && npm run build)
(cd ../forme-errors && npm ci --quiet && npm run build)
(cd ../forme-capability && npm ci --quiet)
(cd ../forme-stage && npm ci --quiet && npm run build)
(cd ../forme-plugin-runner-ts && npm ci --quiet && npm run build)
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --quiet
npm run build
npm test
