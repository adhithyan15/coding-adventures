# Ingot-4 golden corpus (PF46 section 10.3): `check` reads each committed Nib .hex image (an
# input; nib-compiler's own tests prove it equals nib-compiler(<name>.nib), LANG106), requires it
# canonical, assembles U1.asm, fails on any byte of drift in U1.hex / .expect.json, runs both 4004
# oracles in lock step and compares each final state with the table in src/corpus.rs.
# Regenerate with `cargo run -- gen` (writes .expect.json and U1.hex only).
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -q
cargo run --locked -q -- check
# Narrow capability declaration (read/write only under the golden data directory), re-checked every build.
cargo run --locked -q --manifest-path ../../../packages/rust/Cargo.toml -p coding_adventures_ca_capability_analyzer -- --dir .
