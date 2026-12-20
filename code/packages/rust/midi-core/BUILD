# needs-toolchain: python
cargo clippy --locked -p midi-core --all-targets -- -D warnings
cargo test --locked -q -p midi-core --lib -- --nocapture
cargo test --locked -q -p midi-core --doc
cargo test --locked -q -p midi-core --test test_hostile_inputs --test test_pbt
cargo test --locked -q -p midi-core --release --test warrant_evidence
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
cargo run --locked -q -p coding_adventures_warrant_grammar --example gen_evidence -- --check midi-core
# CI-S16 at package level (issue #21974): no allowlisted monkey patches
# remain in this package, and this scoped run keeps it that way.
python3 ../../../scripts/monkey_patch_policy.py check --only code/packages/rust/midi-core
WARRANT_EVIDENCE_OUT=evidence/test-manifest.json cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-flip WARRANT_EVIDENCE_FILTER=/exhaustive/decode_vlq_two_bytes_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-flip-last WARRANT_EVIDENCE_FILTER=/exhaustive/decode_vlq_two_bytes_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/decode_vlq_two_bytes_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/decode_vlq_five_cont_bytes_rejected python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=flip-result-bit WARRANT_EVIDENCE_FILTER=/exhaustive/encode_vlq_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-last-result-byte WARRANT_EVIDENCE_FILTER=/exhaustive/encode_vlq_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/encode_vlq_rejects_overflow python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-flip WARRANT_EVIDENCE_FILTER=/exhaustive/mpe_pitch_bend_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/mpe_pitch_bend_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/mpe_pitch_bend_rejects_invalid_bend python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-flip WARRANT_EVIDENCE_FILTER=/exhaustive/ticks_to_samples_all_ppqn_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/ticks_to_samples_all_ppqn_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/ticks_to_samples_rejects_bad_ppqn python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-flip WARRANT_EVIDENCE_FILTER=/exhaustive/ticks_to_micros_all_ppqn_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/ticks_to_micros_all_ppqn_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/ticks_to_micros_rejects_bad_ppqn python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p midi-core --test warrant_evidence
cargo run --locked -p coding_adventures_ca_assurance_report -- --check assurance_report.json --allow-unverified --profile midi-core --profile-kind transform
