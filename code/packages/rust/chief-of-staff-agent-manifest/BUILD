#!/bin/sh
set -eu

cargo test -p chief-of-staff-agent-manifest -- --nocapture
cargo clippy -p chief-of-staff-agent-manifest --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc -p chief-of-staff-agent-manifest --no-deps
# Sources must not exceed required_capabilities.json (VER08a, #22142).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
