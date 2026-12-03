npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
(cd ../directed-graph && npm ci --quiet)
(cd ../cli-builder && npm ci --quiet)
(cd ../grammar-tools && npm ci --quiet)
(cd ../lexer && npm ci --quiet)
(cd ../dartmouth-basic-lexer && npm ci --quiet && npm run build --silent)
(cd ../state-machine && npm ci --quiet)
(cd ../parser && npm ci --quiet)
node -e "const cwd = require('node:path').basename(process.cwd()); if (cwd !== 'dartmouth-basic-parser') throw new Error('unexpected build directory: ' + cwd)"
npm ci --quiet
npm run build
npm test
