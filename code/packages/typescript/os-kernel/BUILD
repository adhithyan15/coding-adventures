# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../transistors && npm ci --silent
cd ../display && npm ci --silent
cd ../interrupt-handler && npm ci --silent
cd ../logic-gates && npm ci --silent
cd ../arithmetic && npm ci --silent
cd ../cpu-simulator && npm ci --silent
cd ../riscv-simulator && npm ci --silent
npm ci --silent
npm run build
npm test
