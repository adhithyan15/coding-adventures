cargo test --locked -p board-vm-runtime -- --nocapture
cargo test --locked -p board-vm-runtime --features meter-in-memory -- --nocapture
CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true cargo test --locked --release -p board-vm-runtime --features fast-test-hooks --lib --test fast16 --test fast32 -- --nocapture
