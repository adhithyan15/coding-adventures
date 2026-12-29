# needs-toolchain: python
cargo test --locked -q -p adjudication-audit-trail --lib
# VER04h: the evidence harness is generated from code/specs/adjudication-audit-trail.warrant.
# Fail if the checked-in file drifted, rewrite the evidence manifest from a real
# run, and prove each sabotage mode makes the exhaustive suites report `not ok`.
# (Proofs/report gates are a later slice; there is no VER08b jail yet, so
# BUILD_linux carries no strict re-run.)
cargo run --locked -q -p coding_adventures_warrant_grammar --example gen_evidence -- --check adjudication-audit-trail
WARRANT_EVIDENCE_OUT=evidence/test-manifest.json cargo test --locked -q -p adjudication-audit-trail --test warrant_evidence
WARRANT_EVIDENCE_FAULT=flip-result-bit WARRANT_EVIDENCE_FILTER=/exhaustive/ python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p adjudication-audit-trail --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-last-result-byte WARRANT_EVIDENCE_FILTER=/exhaustive/ python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p adjudication-audit-trail --test warrant_evidence
