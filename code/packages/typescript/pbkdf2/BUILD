# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../md5 --silent
npm ci --prefix ../sha1 --silent
npm ci --prefix ../sha256 --silent
npm ci --prefix ../sha512 --silent
npm ci --prefix ../hmac --silent
npm ci --silent
npm run build
npm test
