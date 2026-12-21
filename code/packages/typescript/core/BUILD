# build-tool: deps=typescript/test-bootstrap
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../transistors && npm ci --quiet
cd ../clock && npm ci --quiet
cd ../cpu-pipeline && npm ci --quiet
cd ../directed-graph && npm ci --quiet
cd ../hazard-detection && npm ci --quiet
cd ../logic-gates && npm ci --quiet
cd ../arithmetic && npm ci --quiet
cd ../state-machine && npm ci --quiet
cd ../branch-predictor && npm ci --quiet
cd ../cache && npm ci --quiet
npm ci --quiet
npm run build
npm test
