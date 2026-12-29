cd ../../../../../../packages/typescript/directed-graph && npm ci --quiet
cd ../../../../../../packages/typescript/cli-builder && npm ci --quiet
cd ../../../../../../packages/typescript/grammar-tools && npm ci --quiet
cd ../../../../../../packages/typescript/lexer && npm ci --quiet
cd ../../../../../../packages/typescript/state-machine && npm ci --quiet
cd ../../../../../../packages/typescript/parser && npm ci --quiet
cd ../../../../../../packages/typescript/sql-lexer && npm ci --quiet
cd ../../../../../../packages/typescript/sql-parser && npm ci --quiet
cd ../../../../../../packages/typescript/sql-execution-engine && npm ci --quiet
cd ../../../../../../packages/typescript/storage && npm ci --quiet
cd ../../../../../../packages/typescript/indexeddb && npm ci --quiet
bash ../../../scripts/build-webcomponent.sh
cd .. && npm ci --quiet
cd .. && node node_modules/vitest/vitest.mjs run __tests__/webcomponent-host.test.ts
cd .. && npm run build:webcomponent
