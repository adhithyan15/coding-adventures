# build-tool: deps=typescript/matrix-rust-napi
while ! mkdir /tmp/ts-symbolic-ir-npm.lock 2>/dev/null; do sleep 1; done; (cd ../symbolic-ir && npm ci --quiet && npm run build --silent); EC=$?; rmdir /tmp/ts-symbolic-ir-npm.lock 2>/dev/null; exit $EC
npm ci --prefix ../cas-solve --silent
npm run build --prefix ../cas-solve
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../matrix-rust-napi --silent
npm ci --prefix ../matrix --silent
npm run build --prefix ../matrix
npm ci --quiet
npm run build
npm test
