npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
npm ci --silent
node scripts/sync-source-input-registry.mjs --check
npm run typecheck
npm run test:coverage
