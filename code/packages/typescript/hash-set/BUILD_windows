# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../hash-map --quiet
npm run build --prefix ../hash-map
npm ci --quiet
npm run build
npm test
node --test scripts/pack-release-candidate.test.mjs
npm run test:release-candidate
