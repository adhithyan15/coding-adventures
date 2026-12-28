# build-tool: deps=typescript/disjoint-set
cd ../disjoint-set && npm ci --silent
cd ../disjoint-set && npm run build
cd ../graph && npm ci --silent
npm run build
npm run test:coverage
