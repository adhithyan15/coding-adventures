# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../md5 --quiet
npm ci --prefix ../sha1 --quiet
npm ci --prefix ../sha256 --quiet
npm ci --prefix ../sha512 --quiet
npm ci --prefix ../hmac --quiet
npm ci --quiet
npm run build
npm test
