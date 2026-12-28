# file: closure, leaf to root: npm ci does not install a file: dependency's own
# dependencies, so each one is installed here before this package.
# build-tool: deps=typescript/test-bootstrap,typescript/sir-runtime-exceptions,typescript/sir-runtime-pairs,typescript/sir-runtime-core
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../sir-runtime-exceptions --quiet
npm ci --prefix ../sir-runtime-pairs --quiet
npm ci --prefix ../sir-runtime-core --quiet
npm ci --quiet
npx tsc --noEmit
npx vitest run --coverage
