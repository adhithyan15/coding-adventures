npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
(cd ../der-tlv && npm ci --quiet)
(cd ../der-asn1 && npm ci --quiet)
npm ci --quiet
npm run build
npm run test:coverage
