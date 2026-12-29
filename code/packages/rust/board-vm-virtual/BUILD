# build-tool: deps=rust/board-vm-drivers rust/board-vm-host
cargo test --locked -p board-vm-virtual -- --nocapture
cargo clippy --locked -p board-vm-virtual --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p board-vm-virtual --no-deps
# A virtual board touches no host: no capability, no unsafe, no FFI.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
# The 95% line gate runs only where tarpaulin does; elsewhere say so out loud.
if [ "$(uname -s)" = "Linux" ] && cargo tarpaulin --version >/dev/null 2>&1; then cargo tarpaulin --locked -p board-vm-virtual --lib --tests --engine llvm --skip-clean --include-files 'board-vm-virtual/src/*' --fail-under 95 --out Stdout; else echo "WARNING: coverage NOT measured on this platform ($(uname -s)); the 95% line gate needs Linux with cargo-tarpaulin."; fi
