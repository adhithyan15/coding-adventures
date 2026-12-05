while ! mkdir /tmp/ts-symbolic-ir-npm.lock 2>/dev/null; do sleep 1; done; (cd ../symbolic-ir && npm ci --quiet && npm run build --silent); EC=$?; rmdir /tmp/ts-symbolic-ir-npm.lock 2>/dev/null; exit $EC
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../cas-pattern-matching --quiet
npm run build --prefix ../cas-pattern-matching
npm ci --prefix ../cas-simplify --quiet
npm run build --prefix ../cas-simplify
npm ci --prefix ../cas-factor --quiet
npm run build --prefix ../cas-factor
npm ci --prefix ../symbolic-vm --quiet
npm run build --prefix ../symbolic-vm
npm ci --quiet
npm run build
npm test
