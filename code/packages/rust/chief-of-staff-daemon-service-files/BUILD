#!/bin/sh
set -eu

cargo test --locked -p chief-of-staff-daemon-service-files -- --nocapture
cargo clippy --locked -p chief-of-staff-daemon-service-files --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p chief-of-staff-daemon-service-files --no-deps
# Sources must not exceed required_capabilities.json (VER08a, #22142).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
