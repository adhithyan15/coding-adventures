# rank-statistics now has a file: devDependency on test-bootstrap, so a
# standalone build must install test-bootstrap first.
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../rank-statistics && npm ci --silent && npm run build
cd ../microbenchmark && npm ci --silent && npm run build && npm test
