cd ../../../packages/typescript/directed-graph && npm ci
cd ../../../packages/typescript/state-machine && npm ci
cd ../../../packages/typescript/cli-builder && npm ci
cd ../../../packages/typescript/grammar-tools && npm ci
cd ../../../packages/typescript/lexer && npm ci
cd ../../../packages/typescript/lattice-lexer && npm ci
cd ../../../packages/typescript/parser && npm ci
cd ../../../packages/typescript/lattice-parser && npm ci
cd ../../../packages/typescript/lattice-ast-to-css && npm ci
cd ../../../packages/typescript/lattice-transpiler && npm ci
cd ../../../packages/typescript/vite-plugin-lattice && npm ci
npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
cd ../../../packages/typescript/atbash-cipher && npm ci
npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
cd ../../../packages/typescript/caesar-cipher && npm ci
cd ../../../programs/typescript/cryptography-visualizer && npm ci
npm run build
node ../../../packages/typescript/vite-plugin-lattice/check-dist-cli.mjs dist
node node_modules/vitest/vitest.mjs run
