# build-tool: deps=rust/tls-limb-arithmetic rust/sha256
# needs-toolchain: python
set -e
python3 ../../../specs/data/tls-p256-field-add-sub/oracle.py --check
python3 ../../../specs/data/tls-p256-field-mul/oracle.py --check
python3 ../../../specs/data/tls-p256-field-square-inverse/oracle.py --check
cargo test --locked -p tls-p256-field -- --nocapture
cargo test --release --locked -p tls-p256-field --lib full_f04h_receipts_replay -- --ignored --nocapture
cargo clippy --locked -p tls-p256-field --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p tls-p256-field --no-deps
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked -p tls-p256-field --lib --tests --engine llvm --skip-clean --include-files 'tls-p256-field/src/lib.rs' --fail-under 90 --out Stdout; fi
