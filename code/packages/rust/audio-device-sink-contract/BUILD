# needs-toolchain: python
cargo clippy --locked -p audio-device-sink-contract --all-targets -- -D warnings
cargo test --locked -q -p audio-device-sink-contract --lib -- --nocapture
cargo test --locked -q -p audio-device-sink-contract --doc
cargo test --locked -q -p audio-device-sink-contract --test contract_surface
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
