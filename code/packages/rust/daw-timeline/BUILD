# needs-toolchain: python
cargo clippy --locked -p daw-timeline --all-targets -- -D warnings
cargo test --locked -q -p daw-timeline --lib -- --nocapture
cargo test --locked -q -p daw-timeline --doc
cargo test --locked -q -p daw-timeline --test test_hostile_inputs --test test_pbt --test test_zero_alloc
cargo test --locked -q -p daw-timeline --release --test warrant_evidence
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
cargo test --locked -q -p daw-timeline --test runtime_capability
cargo run --locked -q -p coding_adventures_warrant_grammar --example gen_evidence -- --check daw-timeline
# CI-S16 at package level (issue #21974): no allowlisted monkey patches
# remain in this package, and this scoped run keeps it that way.
python3 ../../../scripts/monkey_patch_policy.py check --only code/packages/rust/daw-timeline
WARRANT_EVIDENCE_OUT=evidence/test-manifest.json cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/ticks_to_samples_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/ticks_to_samples_rejects_bad_ppqn python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/bar_beat_tick_all_sigs_match_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/bar_beat_tick_rejects_bad_ppqn python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/tala_step_all_matras_match_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/tala_step_rejects_zero_matra_ticks python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/quantize_swung_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=off-by-one-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/quantize_swung_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=swap-components WARRANT_EVIDENCE_FILTER=/exhaustive/quantize_swung_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/quantize_swung_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/quantize_rejects_zero_grid python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/split_clip_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=off-by-one-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/split_clip_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=swap-components WARRANT_EVIDENCE_FILTER=/exhaustive/split_clip_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/split_clip_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/split_clip_rejects_zero_duration python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p daw-timeline --test warrant_evidence
cargo run --locked -p coding_adventures_ca_assurance_report -- --check assurance_report.json --allow-unverified --profile daw-timeline --profile-kind transform
