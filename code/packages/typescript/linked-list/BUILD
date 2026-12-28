#!/usr/bin/env bash
set -euo pipefail
npm ci --silent --prefix ../dynamic-array
npm run build --prefix ../dynamic-array
npm ci --silent
npm run build
npm run test:coverage
