# needs-toolchain: python
cargo clippy --locked -p audio-waveform-peaks --all-targets -- -D warnings
cargo test --locked -q -p audio-waveform-peaks --lib -- --nocapture
cargo test --locked -q -p audio-waveform-peaks --doc
cargo test --locked -q -p audio-waveform-peaks --test test_hostile_inputs --test test_pbt
cargo test --locked -q -p audio-waveform-peaks --release --test warrant_evidence
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
cargo test --locked -q -p audio-waveform-peaks --test runtime_capability
cargo run --locked -q -p coding_adventures_warrant_grammar --example gen_evidence -- --check audio-waveform-peaks
python3 ../../../scripts/monkey_patch_policy.py check --only code/packages/rust/audio-waveform-peaks
WARRANT_EVIDENCE_OUT=evidence/test-manifest.json cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/validate_frame_range_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=off-by-one-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/validate_frame_range_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=swap-components WARRANT_EVIDENCE_FILTER=/exhaustive/validate_frame_range_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/validate_frame_range_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_frame_range_rejects_over_cap python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_chunk_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_chunk_bounds_rejects_zero python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/select_mip_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/select_mip_rejects_zero_divisor python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/compute_bucket_span_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=off-by-one-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/compute_bucket_span_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=swap-components WARRANT_EVIDENCE_FILTER=/exhaustive/compute_bucket_span_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/compute_bucket_span_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/compute_bucket_span_rejects_zero_buckets python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_tile_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_tile_budget_rejects_zero python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_work_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_work_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/dirty_stft_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=off-by-one-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/dirty_stft_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=swap-components WARRANT_EVIDENCE_FILTER=/exhaustive/dirty_stft_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/dirty_stft_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/dirty_stft_rejects_zero_hop python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-waveform-peaks --test warrant_evidence
cargo run --locked -p coding_adventures_ca_assurance_report -- --check assurance_report.json --allow-unverified --profile audio-waveform-peaks --profile-kind transform
