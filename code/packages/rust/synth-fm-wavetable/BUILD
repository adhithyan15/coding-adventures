# needs-toolchain: python
cargo clippy --locked -p synth-fm-wavetable --all-targets -- -D warnings
cargo test --locked -q -p synth-fm-wavetable --lib -- --nocapture
cargo test --locked -q -p synth-fm-wavetable --doc
cargo test --locked -q -p synth-fm-wavetable --test hostile_inputs --test test_pbt
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
