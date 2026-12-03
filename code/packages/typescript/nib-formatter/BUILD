# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../pixel-container && npm ci --silent
cd ../directed-graph && npm ci --quiet
cd ../cli-builder && npm ci --quiet
cd ../grammar-tools && npm ci --quiet
cd ../lexer && npm ci --quiet
cd ../state-machine && npm ci --quiet
cd ../parser && npm ci --quiet
cd ../nib-lexer && npm ci --quiet
cd ../nib-parser && npm ci --quiet
cd ../paint-instructions && npm ci --quiet
cd ../paint-vm && npm ci --quiet
cd ../paint-vm-ascii && npm ci --quiet
cd ../format-doc && npm ci --quiet
cd ../format-doc-std && npm ci --quiet
cd ../format-doc-to-paint && npm ci --quiet
npm ci --include=dev --silent
npm run build
npm test
