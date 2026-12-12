cargo test --locked -p hw-proof -- --nocapture
cargo test --locked -p hw-proof --release -- --nocapture
cargo test --locked -p hw-proof --release -- --ignored --nocapture
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --emit-cert effect_certificate.json
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
