cargo test -p chief-of-staff-daemon-authority-provisioning -- --nocapture
if [ "$(uname)" = "Linux" ]; then cargo tarpaulin -p chief-of-staff-daemon-authority-provisioning --out Stdout --skip-clean; fi
# Sources must not exceed required_capabilities.json (VER08a, #22142).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
