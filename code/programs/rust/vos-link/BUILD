# needs-toolchain: python
cargo test --manifest-path Cargo.toml -- --nocapture
# CI-S16 at package level (issue #21974): scoped policy run for this
# program; the fixture harness entry is gone, the paired-writer
# test entry (environment control) remains tracked.
python3 ../../../scripts/monkey_patch_policy.py check --only code/programs/rust/vos-link
cargo run -q --manifest-path ../../../packages/rust/Cargo.toml -p vos-shape-check -- .
cargo run -q --manifest-path Cargo.toml -- check-publish
