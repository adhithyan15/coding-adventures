npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
cd ../../../packages/typescript/logic-gates && npm ci
cd ../../../packages/typescript/transistors && npm ci
cd ../../../packages/typescript/pixel-container && npm ci --quiet
cd ../../../packages/typescript/paint-instructions && npm ci --quiet
cd ../../../packages/typescript/paint-vm && npm ci --quiet
cd ../../../packages/typescript/paint-vm-canvas && npm ci --quiet
cd ../../../packages/typescript/ui-components && npm ci
npm ci
node node_modules/vitest/vitest.mjs run
