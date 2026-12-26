cargo test -p chief-of-staff-agent-stdio-protocol && cargo clippy -p chief-of-staff-agent-stdio-protocol --all-targets -- -D warnings && RUSTDOCFLAGS="-D warnings" cargo doc -p chief-of-staff-agent-stdio-protocol --no-deps
# Sources must not exceed required_capabilities.json (VER08a, #22142).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
