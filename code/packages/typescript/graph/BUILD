# build-tool: deps=typescript/disjoint-set
cd ../disjoint-set && npm ci --silent
cd ../disjoint-set && npm run build
cd ../graph && npm ci --silent
npm run build
node scripts/generate-worker-graph-corpus.mjs --check
npm run test:coverage
bash verification/check-worker-consumer.sh
