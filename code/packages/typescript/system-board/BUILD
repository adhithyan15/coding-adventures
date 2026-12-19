# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../transistors && npm ci --quiet
cd ../bootloader && npm ci --quiet
cd ../display && npm ci --quiet
cd ../interrupt-handler && npm ci --quiet
cd ../logic-gates && npm ci --quiet
cd ../rom-bios && npm ci --quiet
cd ../arithmetic && npm ci --quiet
cd ../cpu-simulator && npm ci --quiet
cd ../riscv-simulator && npm ci --quiet
cd ../os-kernel && npm ci --quiet
npm ci --quiet
npm run build
npm test
