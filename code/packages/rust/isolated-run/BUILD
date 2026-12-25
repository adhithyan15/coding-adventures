# TF02: child-process runner for stack overflows, aborts and hangs.
# One command per line: the build tool runs each line as its own `sh -c`.
cargo test --locked -p isolated-run -- --nocapture
cargo clippy --locked -p isolated-run --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked -p isolated-run --no-deps
# Every host call in src/ is declared in required_capabilities.json.
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
# Line coverage of src/, Linux only. The LLVM engine is required: the tests spawn
# processes, and tarpaulin's ptrace engine dies with SIGILL when they do.
if [ "$(uname -s)" = "Linux" ]; then cargo tarpaulin --locked -p isolated-run --engine llvm --skip-clean --include-files 'isolated-run/src/*' --fail-under 95 --out Stdout; fi
