# needs-toolchain: python
cargo clippy --locked -p audio-edit-core --all-targets -- -D warnings
cargo test --locked -q -p audio-edit-core --lib -- --nocapture
cargo test --locked -q -p audio-edit-core --doc
cargo test --locked -q -p audio-edit-core --test test_hostile_inputs --test test_pbt
cargo test --locked -q -p audio-edit-core --release --test warrant_evidence
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
cargo test --locked -q -p audio-edit-core --test runtime_capability
cargo run --locked -q -p coding_adventures_warrant_grammar --example gen_evidence -- --check audio-edit-core
# CI-S16 at package level (issue #21974): no allowlisted monkey patches
# remain in this package, and this scoped run keeps it that way.
python3 ../../../scripts/monkey_patch_policy.py check --only code/packages/rust/audio-edit-core
WARRANT_EVIDENCE_OUT=evidence/test-manifest.json cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/validate_range_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=off-by-one-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/validate_range_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=swap-components WARRANT_EVIDENCE_FILTER=/exhaustive/validate_range_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/validate_range_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_range_rejects_zero_len python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_xfade_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_xfade_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_piece_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_piece_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_undo_depth_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_undo_depth_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/split_piece_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=off-by-one-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/split_piece_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=swap-components WARRANT_EVIDENCE_FILTER=/exhaustive/split_piece_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/split_piece_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/split_piece_rejects_zero_len python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/cut_length_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/cut_length_rejects_zero_len python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/paste_length_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/paste_length_rejects_zero_clip python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/snap_window_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=off-by-one-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/snap_window_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=swap-components WARRANT_EVIDENCE_FILTER=/exhaustive/snap_window_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/snap_window_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/snap_window_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-edit-core --test warrant_evidence
cargo run --locked -p coding_adventures_ca_assurance_report -- --check assurance_report.json --allow-unverified --profile audio-edit-core --profile-kind transform
