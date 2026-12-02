# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../interpreter-ir && npm ci --quiet
cd ../vm-core && npm ci --quiet
cd ../codegen-core && npm ci --quiet
cd ../jit-core && npm ci --quiet
npm ci --quiet
npm run build
npm test
