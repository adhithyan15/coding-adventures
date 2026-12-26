# Installed leaf-to-root: the test library, then the package under test, then
# this program.
npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
npm ci --prefix ../../../packages/typescript/directed-graph --silent
npm ci --silent
npm run typecheck
npm test
