set -eu
# VER04z G1: the reference reader's answers on the shared source/layout fixtures,
# which go/warrant-syntax must match. Fails if expected.json is stale.
cargo run -q --release -- --check
cargo clippy -q --all-targets -- -D warnings
