npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
# The property engine and the fuzzer the tests run on (KILN22 slice 4).
npm ci --prefix ../pbt --silent
npm run build --prefix ../pbt
npm ci --prefix ../fuzz --silent
npm run build --prefix ../fuzz
npm ci --quiet
npm run build
npm run test:coverage
