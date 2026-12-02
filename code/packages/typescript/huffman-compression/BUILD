# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../heap --quiet
npm run build --prefix ../heap
npm ci --prefix ../huffman-tree --quiet
npm run build --prefix ../huffman-tree
npm ci --quiet
npm run build
npm test
