npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
cd ../../../packages/typescript/transistors && npm ci --quiet
cd ../../../packages/typescript/logic-gates && npm ci --quiet
cd ../../../packages/typescript/arithmetic && npm ci --quiet
cd ../../../packages/typescript/clock && npm ci --quiet
cd ../../../packages/typescript/intel4004-gatelevel && npm ci --quiet
npm ci --quiet
npm test
npm run build
