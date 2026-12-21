# needs-toolchain: python
cargo test --locked -p coding_adventures_sha256 -- --nocapture
# VER04h: the evidence harness is generated from code/specs/sha256.warrant and
# evidence.bindings.  Fail if the checked-in file drifted.
cargo run --locked -q -p coding_adventures_warrant_grammar --example gen_evidence -- --check sha256
# CI-S16 at package level (issue #21974): no allowlisted monkey patches
# remain in this package, and this scoped run keeps it that way.
python3 ../../../scripts/monkey_patch_policy.py check --only code/packages/rust/sha256
# Run the generated harness: every example, exhaustive, property, fuzz suite,
# driver obligation and sabotage control must pass.
cargo test --locked -q -p coding_adventures_sha256 --test warrant_evidence
