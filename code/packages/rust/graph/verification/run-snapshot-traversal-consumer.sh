#!/usr/bin/env bash
set -euo pipefail
rust_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for package in graph test-bootstrap cdcl-sat drat-check lrat-check; do
  cp -a "$rust_root/$package" "$work/$package"
done
cmp "$rust_root/graph/src/concurrent.rs" "$work/graph/src/concurrent.rs"
mkdir -p "$work/consumer/src"
cp "$rust_root/graph/verification/snapshot_traversal_consumer.rs.txt" "$work/consumer/src/main.rs"
cat > "$work/consumer/Cargo.toml" <<'MANIFEST'
[package]
name = "snapshot-traversal-consumer"
version = "0.1.0"
edition = "2021"

[dependencies]
graph = { path = "../graph" }
MANIFEST
(
  cd "$work/consumer"
  export CARGO_NET_OFFLINE=true
  cargo generate-lockfile --offline
  cargo run --locked --offline --quiet
)
