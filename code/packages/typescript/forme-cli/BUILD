cd ../directed-graph && npm ci --silent
cd ../state-machine && npm ci --silent
cd ../cli-builder && npm ci --silent
cd ../grammar-tools && npm ci --silent
cd ../lexer && npm ci --silent
cd ../toml-lexer && npm ci --silent
cd ../parser && npm ci --silent
cd ../toml-parser && npm ci --silent
cd ../forme-dev-server && npm ci --silent
cd ../forme-deploy-runner-core && npm ci --silent
cd ../forme-deploy-runner-fs-adapter && npm ci --silent
cd ../forme-deploy-runner-github-pages-adapter && npm ci --silent
cd ../document-ast && npm ci --silent
cd ../forme-types && npm ci --silent
cd ../forme-errors && npm ci --silent
cd ../forme-capability && npm ci --silent
cd ../forme-stage && npm ci --silent
cd ../forme-pipeline-config && npm ci --silent
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../blake2b && npm ci --silent
cd ../sha512 && npm ci --silent
cd ../ed25519 && npm ci --silent
cd ../forme-manifest && npm ci --silent
cd ../forme-plugin-runner-ts && npm ci --silent
cd ../forme-plugin-host && npm ci --silent
cd ../forme-plugin-installer-core && npm ci --silent
cd ../forme-sandbox-core && npm ci --silent
cd ../forme-sandbox-linux && npm ci --silent && npm run build:native --silent
cd ../forme-sandbox-macos && npm ci --silent && npm run build:native --silent
cd ../forme-sandbox-windows && npm ci --silent && npm run build:native --silent
cd ../forme-identity && npm ci --silent
cd ../forme-cache && npm ci --silent
cd ../forme-orchestrator && npm ci --silent
npm ci --silent && node node_modules/vitest/vitest.mjs run --coverage && npx tsc --noEmit
