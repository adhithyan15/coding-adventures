npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../layout-ir && npm ci --quiet
cd ../layout-text-measure-estimated && npm ci --quiet
cd ../pixel-container && npm ci --quiet
cd ../paint-instructions && npm ci --quiet
cd ../layout-flexbox && npm ci --quiet
cd ../layout-to-paint && npm ci --quiet
cd ../directed-graph && npm ci --quiet
cd ../cli-builder && npm ci --quiet
cd ../grammar-tools && npm ci --quiet
cd ../lexer && npm ci --quiet
cd ../state-machine && npm ci --quiet
cd ../parser && npm ci --quiet
cd ../mosaic-lexer && npm ci --quiet
cd ../mosaic-parser && npm ci --quiet
cd ../mosaic-analyzer && npm ci --quiet
npm ci --quiet
npx vitest run --coverage
