while ! mkdir /tmp/ts-symbolic-ir-npm.lock 2>/dev/null; do sleep 1; done; (cd ../symbolic-ir && npm ci --quiet); EC=$?; rmdir /tmp/ts-symbolic-ir-npm.lock 2>/dev/null; exit $EC
cd ../cas-pattern-matching && npm ci --quiet
cd ../cas-simplify && npm ci --quiet
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../cas-factor && npm ci --quiet
cd ../symbolic-vm && npm ci --quiet
npm ci --quiet
npm run build
npx vitest run --coverage
