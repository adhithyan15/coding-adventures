npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
(cd ../spice-engine && npm ci --quiet && npm run build)
npm ci --quiet
npm run build
node node_modules/vitest/vitest.mjs run
