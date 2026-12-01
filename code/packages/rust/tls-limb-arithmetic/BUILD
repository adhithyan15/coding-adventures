# needs-toolchain: python
python3 ../../../specs/data/tls-fixed-width-limb-arithmetic/oracle.py --check
python3 ../../../specs/data/tls-fixed-width-limb-multiply/oracle.py --check
cargo test --locked -p tls-limb-arithmetic -- --nocapture
cargo clippy --locked -p tls-limb-arithmetic --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p tls-limb-arithmetic --no-deps
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked -p tls-limb-arithmetic --lib --tests --engine llvm --skip-clean --include-files 'tls-limb-arithmetic/src/*' --fail-under 90 --out Stdout; fi
