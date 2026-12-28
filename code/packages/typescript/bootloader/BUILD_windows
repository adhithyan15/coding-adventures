# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../transistors && npm ci --silent && cd ../logic-gates && npm ci --silent && cd ../arithmetic && npm ci --silent && cd ../cpu-simulator && npm ci --silent && cd ../riscv-simulator && npm ci --silent && cd ../bootloader && npm ci --silent
npm run build
npm test
