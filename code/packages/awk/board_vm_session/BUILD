# build-tool: deps=rust/board-vm-session-bin
cargo build --locked --manifest-path ../../rust/Cargo.toml -p board-vm-session-bin --target-dir ../../rust/target
sh tests/run.sh "$PWD/../../rust/target/debug/board-vm-session" --coverage
