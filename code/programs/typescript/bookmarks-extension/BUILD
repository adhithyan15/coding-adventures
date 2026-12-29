npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
cd ../../../packages/typescript/browser-extension-toolkit && npm ci --silent
npm ci --silent
node node_modules/vitest/vitest.mjs run --coverage
