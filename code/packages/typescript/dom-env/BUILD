#!/usr/bin/env bash
# needs-toolchain: python
set -euo pipefail
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --quiet
# The compile list in tsconfig.json is written by hand: an unlisted or missing
# src/ file fails here, before anything is compiled.
python3 ../../../scripts/check_source_list.py .
npm run build
npm run test:coverage
