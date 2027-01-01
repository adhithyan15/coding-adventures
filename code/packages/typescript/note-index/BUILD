npm ci --prefix ../filesystem-contracts --ignore-scripts --quiet && npm run build --prefix ../filesystem-contracts
npm ci --prefix ../filesystem-test-kit --ignore-scripts --quiet && npm run build --prefix ../filesystem-test-kit
npm ci --ignore-scripts --quiet
python3 ../../../scripts/check_source_list.py .
npm run build
npm test
