# needs-toolchain: python
cargo test --locked -q -p logic-engine --lib --test test_family_relations --test test_governing_precedence --test test_lr_aggregation --test test_probabilistic_search --test test_quote_and_snapshot --test test_recursion_guards --test test_verify
# VER04h: the evidence harness is generated from code/specs/logic-engine.warrant.
# Fail if the checked-in file drifted, rewrite the evidence manifest from a real
# run, and prove each sabotage mode makes the exhaustive suites report `not ok`.
# (Proofs/report gates are a later slice; there is no VER08b jail yet, so
# BUILD_linux carries no strict re-run.)
cargo run --locked -q -p coding_adventures_warrant_grammar --example gen_evidence -- --check logic-engine
# CI-S16 at package level (issue #21974): this package never had an
# allowlist entry (seed gap), and this scoped run keeps it finding-free
# without the repo-wide metadata step.
python3 ../../../scripts/monkey_patch_policy.py check --only code/packages/rust/logic-engine
WARRANT_EVIDENCE_OUT=evidence/test-manifest.json cargo test --locked -q -p logic-engine --test warrant_evidence
WARRANT_EVIDENCE_FAULT=flip-result-bit WARRANT_EVIDENCE_FILTER=/exhaustive/ python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p logic-engine --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-last-result-byte WARRANT_EVIDENCE_FILTER=/exhaustive/ python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p logic-engine --test warrant_evidence
