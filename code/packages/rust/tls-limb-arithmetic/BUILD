# needs-toolchain: python
python3 ../../../specs/data/tls-fixed-width-limb-arithmetic/oracle.py --check
cargo test --locked -p tls-limb-arithmetic -- --nocapture
cargo clippy --locked -p tls-limb-arithmetic --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p tls-limb-arithmetic --no-deps
if [ "$(uname)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked -p tls-limb-arithmetic --out Stdout --skip-clean --fail-under 90; fi
