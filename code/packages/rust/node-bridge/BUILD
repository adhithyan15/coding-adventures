# node-bridge's napi_* imports have no tests of their own: they are exercised
# by the addons built on it (font-parser-node's smoke test
# loads a real cdylib into Node.js).  Here we prove it builds, and is lint-clean,
# on every OS.
cargo build --locked --release -p node-bridge
cargo clippy --locked -p node-bridge --all-targets -- -D warnings
# The conversion limits have no N-API calls, so they are tested without Node.
cargo test --locked -p node-bridge --test bounded
