# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../document-ast --silent
npm ci --prefix ../document-ast-to-html --silent
npm ci --silent
npm run build
npm test
