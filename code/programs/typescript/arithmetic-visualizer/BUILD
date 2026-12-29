npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
cd ../../../packages/typescript/transistors && npm ci --quiet
cd ../../../packages/typescript/logic-gates && npm ci --quiet
cd ../../../packages/typescript/pixel-container && npm ci --quiet
cd ../../../packages/typescript/paint-instructions && npm ci --quiet
cd ../../../packages/typescript/paint-vm && npm ci --quiet
cd ../../../packages/typescript/paint-vm-canvas && npm ci --quiet
cd ../../../packages/typescript/ui-components && npm ci --quiet
cd ../../../packages/typescript/arithmetic && npm ci --quiet
cd ../../../packages/typescript/intel4004-gatelevel && npm ci --quiet
npm ci --quiet
node node_modules/vitest/vitest.mjs run
