#!/usr/bin/env bash
set -euo pipefail

wasm-pack build --target nodejs --release --no-opt --out-dir pkg --locked
node consumer.mjs
