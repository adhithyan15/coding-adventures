npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
(cd ../pixel-container && npm ci --quiet)
(cd ../paint-instructions && npm ci --quiet)
(cd ../paint-vm && npm ci --quiet)
(cd ../paint-vm-svg && npm ci --quiet)
(cd ../human-language-data && npm ci --quiet)
(cd ../human-language-data && npm run build --silent)
npm ci --silent
npm run check:doc-shards
node node_modules/vitest/vitest.mjs run --coverage
