# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../hash-map --silent
npm run build --prefix ../hash-map
npm ci --prefix ../hash-set --silent
npm run build --prefix ../hash-set
npm ci --prefix ../heap --silent
npm run build --prefix ../heap
npm ci --prefix ../hyperloglog --silent
npm ci --prefix ../resp-protocol --silent
npm ci --prefix ../in-memory-data-store-protocol --silent
npm ci --prefix ../skip-list --silent
npm ci --prefix ../in-memory-data-store-engine --silent
npm run build --prefix ../in-memory-data-store-engine
npm ci --silent
npm run build
npm test
