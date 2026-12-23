# needs-toolchain: python
cargo clippy --locked -p audio-project-bundle --all-targets -- -D warnings
cargo test --locked -q -p audio-project-bundle --lib -- --nocapture
cargo test --locked -q -p audio-project-bundle --doc
cargo test --locked -q -p audio-project-bundle --test test_hostile_inputs --test test_pbt
cargo test --locked -q -p audio-project-bundle --release --test warrant_evidence
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
cargo test --locked -q -p audio-project-bundle --test runtime_capability
cargo run --locked -q -p coding_adventures_warrant_grammar --example gen_evidence -- --check audio-project-bundle
python3 ../../../scripts/monkey_patch_policy.py check --only code/packages/rust/audio-project-bundle
WARRANT_EVIDENCE_OUT=evidence/test-manifest.json cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_manifest_bytes_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_manifest_bytes_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_asset_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_asset_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_journal_step_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_journal_step_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/verify_chain_step_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/verify_chain_step_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_path_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_path_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_work_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_work_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_alloc_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_alloc_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/validate_edl_label_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=off-by-one-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/validate_edl_label_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=swap-components WARRANT_EVIDENCE_FILTER=/exhaustive/validate_edl_label_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/validate_edl_label_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_edl_label_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-project-bundle --test warrant_evidence
cargo run --locked -p coding_adventures_ca_assurance_report -- --check assurance_report.json --allow-unverified --profile audio-project-bundle --profile-kind transform
