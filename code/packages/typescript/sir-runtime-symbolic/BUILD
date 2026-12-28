# file: closure, leaf to root: npm ci does not install a file: dependency's own
# dependencies, so each one is installed here before this package. symbolic-ir
# and cas-pattern-matching export dist/ to plain Node, so they are built too.
# The lock is the one other symbolic-ir consumers hold: two concurrent npm ci
# runs in one directory corrupt its node_modules.
# build-tool: deps=typescript/test-bootstrap,typescript/symbolic-ir,typescript/cas-pattern-matching
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
while ! mkdir /tmp/ts-symbolic-ir-npm.lock 2>/dev/null; do sleep 1; done; (cd ../symbolic-ir && npm ci --quiet && npm run build --silent); EC=$?; rmdir /tmp/ts-symbolic-ir-npm.lock 2>/dev/null; exit $EC
npm ci --prefix ../cas-pattern-matching --quiet
npm run build --prefix ../cas-pattern-matching
npm ci --quiet
npx tsc --noEmit
npx vitest run --coverage
