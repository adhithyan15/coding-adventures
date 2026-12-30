#!/usr/bin/env bash
set -euo pipefail

package_dir=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# The library source is copied, not referenced by its original workspace.
# The external consumer's manifest uses only that copied local package.
mkdir -p "$tmp/graph" "$tmp/consumer/src"
cp -R "$package_dir/src" "$tmp/graph/src"
cat > "$tmp/graph/Cargo.toml" <<'TOML'
[package]
name = "graph"
version = "0.1.0"
edition = "2021"
TOML
cat > "$tmp/consumer/Cargo.toml" <<'TOML'
[package]
name = "bipartite-external-consumer"
version = "0.1.0"
edition = "2021"

[dependencies]
graph = { path = "../graph" }
TOML
cp "$package_dir/tests/consumers/bipartite-consumer.rs.txt" "$tmp/consumer/src/main.rs"

(
  cd "$tmp/consumer"
  export CARGO_NET_OFFLINE=true
  cargo generate-lockfile --offline
  cargo test --locked --offline
  cargo run --locked --offline
)
