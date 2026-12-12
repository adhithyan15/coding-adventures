# Build the VS Code extension package. Compiles TypeScript into ./out/
# and bundles with esbuild, then runs unit tests via node --test.
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --silent
npm run build
npm test
