# needs-toolchain: python
cargo clippy --locked -p audio-midi-editing --all-targets -- -D warnings
cargo test --locked -q -p audio-midi-editing --lib -- --nocapture
cargo test --locked -q -p audio-midi-editing --doc
cargo test --locked -q -p audio-midi-editing --test test_hostile_inputs --test test_pbt
cargo test --locked -q -p audio-midi-editing --release
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
cargo test --locked -q -p audio-midi-editing --test runtime_capability
python3 ../../../scripts/monkey_patch_policy.py check --only code/packages/rust/audio-midi-editing
