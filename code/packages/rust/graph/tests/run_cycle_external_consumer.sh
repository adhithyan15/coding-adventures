#!/usr/bin/env bash
set -euo pipefail

repo=$(git rev-parse --show-toplevel)
package=code/packages/rust/graph
cargo=${CARGO:?set CARGO to the pinned cargo executable}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/graph/src" "$tmp/consumer/src"
cp "$repo/$package/src/"*.rs "$tmp/graph/src/"
cat > "$tmp/graph/Cargo.toml" <<'TOML'
[package]
name = "graph"
version = "0.1.0"
edition = "2021"
TOML
cp "$repo/$package/tests/cycle_external_consumer.rs.txt" "$tmp/consumer/src/main.rs"
cat > "$tmp/consumer/Cargo.toml" <<'TOML'
[package]
name = "cycle_external_consumer"
version = "0.1.0"
edition = "2021"

[dependencies]
graph = { path = "../graph" }
TOML
(
  cd "$tmp/consumer"
  CARGO_TARGET_DIR="$tmp/target" "$cargo" generate-lockfile --offline
  CARGO_TARGET_DIR="$tmp/target" "$cargo" test --locked --offline
  CARGO_TARGET_DIR="$tmp/target" "$cargo" run --locked --offline --quiet
)
