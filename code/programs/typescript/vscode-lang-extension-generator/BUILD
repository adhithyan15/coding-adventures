# tests/twig-vscode-drift.test.ts reads the tracked twig-vscode copy, so a
# change there has to run these tests too.
# build-tool: deps=typescript/twig-vscode
(cd ../../../packages/typescript/directed-graph && npm ci --silent)
(cd ../../../packages/typescript/state-machine && npm ci --silent)
(cd ../../../packages/typescript/cli-builder && npm ci --silent)
npm ci --silent
./node_modules/.bin/vitest run --coverage
