# build-tool: deps=typescript/blake2b,typescript/directed-graph,typescript/document-ast,typescript/document-ast-to-html,typescript/forme-cli,typescript/forme-dev-server,typescript/forme-doc-heading-anchors,typescript/forme-doc-syntax-highlighter,typescript/forme-emit-site-fs,typescript/forme-identity,typescript/forme-load-assets-fs,typescript/forme-orchestrator,typescript/forme-parse-markdown,typescript/forme-pipeline-config,typescript/forme-resolve-asset-refs-fs,typescript/forme-router,typescript/forme-source-fs,typescript/forme-stage,typescript/forme-types,typescript/gfm-parser,typescript/state-machine,typescript/mermaid-diagram-image,typescript/sha256,typescript/diagram-ir,typescript/diagram-layout-graph,typescript/diagram-to-paint,typescript/pixel-container,typescript/paint-instructions,typescript/paint-vm,typescript/paint-vm-svg,typescript/dot-parser,typescript/forme-style-lattice,typescript/grammar-tools,typescript/lattice-ast-to-css,typescript/lattice-lexer,typescript/lattice-parser,typescript/lattice-transpiler,typescript/lexer,typescript/parser,typescript/json-lexer,typescript/typescript-lexer
cd ../../packages/typescript/sha256 && npm ci --quiet && npm run build --silent
cd ../../packages/typescript/blake2b && npm ci --quiet
cd ../../packages/typescript/document-ast && npm ci --quiet
cd ../../packages/typescript/document-ast-to-html && npm ci --quiet
cd ../../packages/typescript/forme-doc-heading-anchors && npm ci --quiet
cd ../../packages/typescript/cli-builder && npm ci --quiet
cd ../../packages/typescript/grammar-tools && npm ci --quiet
cd ../../packages/typescript/lexer && npm ci --quiet
cd ../../packages/typescript/parser && npm ci --quiet
cd ../../packages/typescript/diagram-ir && npm ci --quiet
cd ../../packages/typescript/pixel-container && npm ci --quiet
cd ../../packages/typescript/paint-instructions && npm ci --quiet
cd ../../packages/typescript/paint-vm && npm ci --quiet
cd ../../packages/typescript/paint-vm-svg && npm ci --quiet
cd ../../packages/typescript/diagram-layout-graph && npm ci --quiet && npm run build --silent
cd ../../packages/typescript/dot-parser && npm ci --quiet && npm run build --silent
cd ../../packages/typescript/diagram-to-paint && npm ci --quiet && npm run build --silent
cd ../../packages/typescript/mermaid-diagram-image && npm ci --quiet
cd ../../packages/typescript/lattice-transpiler && npm ci --quiet
cd ../../packages/typescript/forme-types && npm ci --quiet
cd ../../packages/typescript/forme-identity && npm ci --quiet
cd ../../packages/typescript/forme-style-lattice && npm ci --quiet
cd ../../packages/typescript/forme-errors && npm ci --quiet
cd ../../packages/typescript/forme-capability && npm ci --quiet
cd ../../packages/typescript/forme-stage && npm ci --quiet
cd ../../packages/typescript/state-machine && npm ci --quiet
cd ../../packages/typescript/gfm-parser && npm ci --quiet
cd ../../packages/typescript/forme-parse-markdown && npm ci --quiet
cd ../../packages/typescript/forme-source-fs && npm ci --quiet
cd ../../packages/typescript/forme-router && npm ci --quiet
cd ../../packages/typescript/forme-load-assets-fs && npm ci --quiet
cd ../../packages/typescript/forme-resolve-asset-refs-fs && npm ci --quiet
cd ../../packages/typescript/forme-emit-site-fs && npm ci --quiet
cd ../../packages/typescript/forme-pipeline-config && npm ci --quiet
cd ../../packages/typescript/forme-orchestrator && npm ci --quiet
cd ../../packages/typescript/json-lexer && npm ci --quiet
cd ../../packages/typescript/typescript-lexer && npm ci --quiet
cd ../../packages/typescript/forme-doc-syntax-highlighter && npm ci --quiet && npm run build --silent
npm ci --no-audit --no-fund && npm run clean && npm run build && npm run test:build && npx tsc --noEmit && test -s dist/products/index.html && test -s dist/products/build-report.json && test -s dist/products/build-report/index.html && for f in data/*.product; do test -s dist/products/$(basename $f .product)/index.html || exit 1; done && test -s dist/products/packages/index.html && test -s dist/products/packages/cli-builder/index.html && test -s dist/products/cli-builder/docs/index.html && test -s dist/products/forme/docs/built-with-forme/index.html && ! grep -R "forme-asset:" dist && ! grep -R "<script" dist
