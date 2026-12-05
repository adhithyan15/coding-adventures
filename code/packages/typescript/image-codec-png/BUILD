# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../pixel-container --silent
npm ci --prefix ../lzss --silent
npm run build --prefix ../lzss
npm ci --prefix ../zip --silent
npm run build --prefix ../zip
npm ci --silent
npm run build
npm test
