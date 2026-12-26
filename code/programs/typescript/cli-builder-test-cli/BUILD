# Installed leaf-to-root: the test library, then the package's own
# dependencies, then the package under test, then the directed-graph test
# kit (whose own dependencies are already installed above), then this program.
npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
npm ci --prefix ../../../packages/typescript/directed-graph --silent
npm ci --prefix ../../../packages/typescript/state-machine --silent
npm ci --prefix ../../../packages/typescript/cli-builder --silent
npm ci --prefix ../../../packages/typescript/directed-graph-test-kit --silent
npm ci --silent
npm run typecheck
npm test
