cargo test --locked -p hardware-vm -- --nocapture
# G2 scale: the 1M-cell design (the format's largest) needs an optimised build to finish in
# seconds; it is #[ignore]d in the debug run above and executed here in release.
cargo test --locked -q --release -p hardware-vm --test hostile_cwe400_770_407_resources -- --ignored
# The library is pure: no capability, test code included (the analyzer reads it).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
# The committed effect certificate is re-verified every build (a source edit that leaves it stale fails here).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
