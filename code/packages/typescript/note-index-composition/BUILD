npm ci --prefix ../filesystem-contracts --ignore-scripts --quiet && npm run build --prefix ../filesystem-contracts
npm ci --prefix ../filesystem-test-kit --ignore-scripts --quiet && npm run build --prefix ../filesystem-test-kit
npm ci --prefix ../filesystem-memory-implementation --ignore-scripts --quiet && npm run build --prefix ../filesystem-memory-implementation
npm ci --prefix ../note-index --ignore-scripts --quiet && npm run build --prefix ../note-index
npm ci --ignore-scripts --quiet
python3 ../../../scripts/check_source_list.py .
npm run build
npm test
