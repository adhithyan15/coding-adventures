# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../md5 && npm ci --silent
cd ../sha1 && npm ci --silent
cd ../sha256 && npm ci --silent
cd ../sha512 && npm ci --silent
cd ../hmac && npm ci --silent
cd ../pbkdf2 && npm ci --silent
npm ci --silent
npm run build
npm test
