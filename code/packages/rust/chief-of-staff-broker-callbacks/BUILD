#!/bin/sh
set -eu

cargo test -p chief-of-staff-broker-callbacks -- --nocapture
cargo clippy -p chief-of-staff-broker-callbacks --all-targets -- -D warnings
# Sources must not exceed required_capabilities.json (VER08a, #22142).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
