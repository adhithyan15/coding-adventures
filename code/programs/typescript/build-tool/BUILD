npm ci --silent
node scripts/sync-source-input-registry.mjs --check
npm run typecheck
node node_modules/vitest/vitest.mjs run --coverage
