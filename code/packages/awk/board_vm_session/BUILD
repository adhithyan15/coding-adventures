# build-tool: deps=rust/board-vm-cli
cargo build --locked --manifest-path ../../rust/Cargo.toml -p board-vm-cli --bin board-vm-session --target-dir ../../rust/target
sh tests/run.sh "$PWD/../../rust/target/debug/board-vm-session" --coverage
