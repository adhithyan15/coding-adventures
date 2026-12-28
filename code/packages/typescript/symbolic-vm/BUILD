# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../cas-factor --silent
npm run build --prefix ../cas-factor
npm ci --prefix ../symbolic-ir --silent
npm run build --prefix ../symbolic-ir
npm ci --prefix ../cas-pattern-matching --silent
npm run build --prefix ../cas-pattern-matching
npm ci --prefix ../cas-simplify --silent
npm run build --prefix ../cas-simplify
npm ci --silent
npm run build
npm test
