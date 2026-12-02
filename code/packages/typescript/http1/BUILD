npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
(cd ../http-core && NPM_CONFIG_CACHE=.npm-cache npm ci --silent)
NPM_CONFIG_CACHE=.npm-cache npm ci --silent
NPM_CONFIG_CACHE=.npm-cache npx vitest run --coverage
