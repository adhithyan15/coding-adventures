# build-tool: deps=typescript/test-bootstrap
cd ../document-ast && npm ci --silent
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../blake2b && npm ci --silent
cd ../forme-capability && npm ci --silent
cd ../forme-errors && npm ci --silent
cd ../forme-types && npm ci --silent
cd ../forme-identity && npm ci --silent
cd ../forme-stage && npm ci --silent
cd ../forme-style-ir && npm ci --silent
cd ../forme-style-to-terminal && npm ci --silent
cd ../forme-interactivity-ir && npm ci --silent
npm ci --silent
npm run build
npm test
