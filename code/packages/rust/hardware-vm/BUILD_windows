cargo test --locked -p hardware-vm -- --nocapture
# Release-only tests: the largest accepted netlist (100,000 cells, the format's limit) and the
# 1,000-cell x 10,000-cycle benchmark are #[ignore]d in the debug run above and executed here.
cargo test --locked -q --release -p hardware-vm --test hostile_cwe400_770_407_resources -- --ignored
cargo test --locked -q --release -p hardware-vm --test test_hnl -- --ignored
# The library is pure: no capability, test code included (the analyzer reads it).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
# The committed effect certificate is re-verified every build (a source edit that leaves it stale fails here).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
