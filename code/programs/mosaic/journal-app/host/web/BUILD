bash ../../scripts/build-web.sh
npm ci --quiet
node node_modules/vitest/vitest.mjs run
npx tsc -b
npx vite build
