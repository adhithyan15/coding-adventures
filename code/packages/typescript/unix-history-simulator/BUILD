#!/usr/bin/env bash
set -euo pipefail

npm ci --prefix ../fuzz --quiet
npm ci --prefix ../sat-solver --quiet
npm run build --prefix ../sat-solver
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --quiet
npm run build
npm test
