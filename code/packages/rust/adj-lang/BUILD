# needs-toolchain: python
cargo test --locked -q -p adj-lang --lib --test formula_source_map --test annotations
# VER04h: the evidence harness is generated from code/specs/adj-lang.warrant.
# Fail if the checked-in file drifted, rewrite the evidence manifest from a real
# run, and prove each sabotage mode makes the exhaustive suites report `not ok`.
# (Proofs/report gates are a later slice; there is no VER08b jail yet, so
# BUILD_linux carries no strict re-run.)
cargo run --locked -q -p coding_adventures_warrant_grammar --example gen_evidence -- --check adj-lang
# CI-S16 at package level (issue #21974): no allowlisted monkey patches
# remain in this package, and this scoped run keeps it that way.
python3 ../../../scripts/monkey_patch_policy.py check --only code/packages/rust/adj-lang
WARRANT_EVIDENCE_OUT=evidence/test-manifest.json cargo test --locked -q -p adj-lang --test warrant_evidence
WARRANT_EVIDENCE_FAULT=flip-result-bit WARRANT_EVIDENCE_FILTER=/exhaustive/ python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p adj-lang --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-last-result-byte WARRANT_EVIDENCE_FILTER=/exhaustive/ python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p adj-lang --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/ python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p adj-lang --test warrant_evidence
