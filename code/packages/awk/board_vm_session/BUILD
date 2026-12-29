# The client drives the Rust board-vm-session binary this file builds. The build
# tool cannot infer that from `cargo --manifest-path` in a non-Rust package (and
# does not know AWK), so the edge is declared: a change to that crate, or to
# anything it links, reruns this package (#24265).
# build-tool: deps=rust/board-vm-session
cargo build --locked --manifest-path ../../rust/Cargo.toml -p board-vm-session --target-dir ../../rust/target
sh tests/run.sh "$PWD/../../rust/target/debug/board-vm-session" --coverage
