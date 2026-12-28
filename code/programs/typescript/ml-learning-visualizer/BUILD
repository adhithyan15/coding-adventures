# build-tool: deps=typescript/matrix-rust-napi
npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
(cd ../../../packages/typescript/directed-graph && npm ci)
(cd ../../../packages/typescript/matrix-rust-napi && npm ci)
(cd ../../../packages/typescript/matrix && npm ci)
(cd ../../../packages/typescript/multi-directed-graph && npm ci)
(cd ../../../packages/typescript/neural-network && npm ci)
(cd ../../../packages/typescript/neural-graph-vm && npm ci)
(cd ../../../packages/typescript/pixel-container && npm ci)
(cd ../../../packages/typescript/paint-instructions && npm ci)
(cd ../../../packages/typescript/paint-vm && npm ci)
(cd ../../../packages/typescript/paint-vm-svg && npm ci)
(cd ../../../packages/typescript/two-layer-network && npm ci)
(cd ../../../packages/typescript/state-machine && npm ci)
(cd ../../../packages/typescript/cli-builder && npm ci)
(cd ../../../packages/typescript/grammar-tools && npm ci)
(cd ../../../packages/typescript/lexer && npm ci)
(cd ../../../packages/typescript/parser && npm ci)
(cd ../../../packages/typescript/lattice-lexer && npm ci)
(cd ../../../packages/typescript/lattice-parser && npm ci)
(cd ../../../packages/typescript/lattice-ast-to-css && npm ci)
(cd ../../../packages/typescript/lattice-transpiler && npm ci)
(cd ../../../packages/typescript/vite-plugin-lattice && npm ci)
npm ci
npm run build
node ../../../packages/typescript/vite-plugin-lattice/check-dist-cli.mjs dist
npx vitest run
