# The client drives the Rust board-vm-session binary this file builds, so a
# change to that crate, or to anything it links, reruns this package (#24265).
# The Go build tool infers the edge from the cargo line (#24274); it is also
# declared, since this package has no other metadata to show it.
# build-tool: deps=rust/board-vm-session
cargo build --locked --manifest-path ../../rust/Cargo.toml -p board-vm-session --target-dir ../../rust/target
sh tests/run.sh "$PWD/../../rust/target/debug/board-vm-session" --coverage
