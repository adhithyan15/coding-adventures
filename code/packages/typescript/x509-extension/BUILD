# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
(cd ../der-tlv && npm ci --quiet && npm run build --silent)
(cd ../der-asn1 && npm ci --quiet && npm run build --silent)
npm ci --quiet
npm run build
npm test
