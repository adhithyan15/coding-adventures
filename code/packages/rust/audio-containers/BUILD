# needs-toolchain: python
cargo clippy --locked -p audio-containers --all-targets -- -D warnings
cargo test --locked -q -p audio-containers --lib -- --nocapture
cargo test --locked -q -p audio-containers --doc
cargo test --locked -q -p audio-containers --test test_hostile_inputs --test test_pbt
cargo test --locked -q -p audio-containers --release --test warrant_evidence
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
cargo test --locked -q -p audio-containers --test runtime_capability
cargo run --locked -q -p coding_adventures_warrant_grammar --example gen_evidence -- --check audio-containers
python3 ../../../scripts/monkey_patch_policy.py check --only code/packages/rust/audio-containers
WARRANT_EVIDENCE_OUT=evidence/test-manifest.json cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_container_bytes_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_container_bytes_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_chunk_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_chunk_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_audio_frame_bytes_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_audio_frame_bytes_rejects_zero_ch python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/validate_flac_block_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=off-by-one-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/validate_flac_block_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=swap-components WARRANT_EVIDENCE_FILTER=/exhaustive/validate_flac_block_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/validate_flac_block_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_flac_block_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_flac_rice_partition_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_flac_rice_partition_rejects_zero_block python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/validate_au_header_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=off-by-one-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/validate_au_header_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=swap-components WARRANT_EVIDENCE_FILTER=/exhaustive/validate_au_header_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/validate_au_header_bounds_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_au_header_bounds_rejects_over_cap python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_label_count_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_label_count_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=drop-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/checked_riff_chunk_end_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=off-by-one-consumed WARRANT_EVIDENCE_FILTER=/exhaustive/checked_riff_chunk_end_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=swap-components WARRANT_EVIDENCE_FILTER=/exhaustive/checked_riff_chunk_end_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=ok-as-err WARRANT_EVIDENCE_FILTER=/exhaustive/checked_riff_chunk_end_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/checked_riff_chunk_end_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-containers --test warrant_evidence
cargo run --locked -p coding_adventures_ca_assurance_report -- --check assurance_report.json --allow-unverified --profile audio-containers --profile-kind transform
