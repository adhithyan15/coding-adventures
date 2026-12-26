# needs-toolchain: python
cargo clippy --locked -p indian-music-theory --all-targets -- -D warnings
cargo test --locked -q -p indian-music-theory --lib -- --nocapture
cargo test --locked -q -p indian-music-theory --doc
cargo test --locked -q -p indian-music-theory --test test_hostile_inputs --test test_pbt
cargo test --locked -q -p indian-music-theory --release --test warrant_evidence
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
cargo test --locked -q -p indian-music-theory --test runtime_capability
cargo run --locked -q -p coding_adventures_warrant_grammar --example gen_evidence -- --check indian-music-theory
# CI-S16 at package level (issue #21974): no allowlisted monkey patches
# remain in this package, and this scoped run keeps it that way.
python3 ../../../scripts/monkey_patch_policy.py check --only code/packages/rust/indian-music-theory
WARRANT_EVIDENCE_OUT=evidence/test-manifest.json cargo test --locked -q -p indian-music-theory --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/shruti_ratio_all_u8_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p indian-music-theory --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/shruti_ratio_all_u8_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p indian-music-theory --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/melakarta_swaras_all_u8_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p indian-music-theory --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/melakarta_swaras_all_u8_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p indian-music-theory --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/tihai_solve_bedam_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p indian-music-theory --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/tihai_solve_bedam_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p indian-music-theory --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/mpe_pitch_bend_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p indian-music-theory --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/mpe_pitch_bend_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p indian-music-theory --test warrant_evidence
cargo run --locked -p coding_adventures_ca_assurance_report -- --check assurance_report.json --allow-unverified --profile indian-music-theory --profile-kind transform
