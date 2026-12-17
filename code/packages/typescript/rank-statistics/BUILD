# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --quiet
npm run build --silent
npm run typecheck:test --silent
npm run test:coverage --silent
npm run test:installed --silent
