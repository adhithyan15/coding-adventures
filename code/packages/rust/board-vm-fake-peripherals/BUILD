cargo test --locked -p board-vm-fake-peripherals -- --nocapture
cargo clippy --locked -p board-vm-fake-peripherals --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p board-vm-fake-peripherals --no-deps
# The library is pure: no capability, no unsafe, no FFI (the analyzer reads the sources).
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
# The 95% line gate runs only where tarpaulin does; elsewhere say so out loud.
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked -p board-vm-fake-peripherals --lib --tests --engine llvm --skip-clean --include-files 'board-vm-fake-peripherals/src/*' --fail-under 95 --out Stdout; else echo "WARNING: coverage NOT measured on this platform ($(uname -s)); the 95% line gate needs Linux with cargo-tarpaulin."; fi
