# needs-toolchain: python
cargo clippy --locked -p audio-routing-graph --all-targets -- -D warnings
cargo test --locked -q -p audio-routing-graph --lib -- --nocapture
cargo test --locked -q -p audio-routing-graph --doc
cargo test --locked -q -p audio-routing-graph --test test_hostile_inputs --test test_pbt
cargo test --locked -q -p audio-routing-graph --release --test warrant_evidence
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --check-module
cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir . --verify-cert effect_certificate.json
cargo test --locked -q -p audio-routing-graph --test runtime_capability
cargo run --locked -q -p coding_adventures_warrant_grammar --example gen_evidence -- --check audio-routing-graph
python3 ../../../scripts/monkey_patch_policy.py check --only code/packages/rust/audio-routing-graph
WARRANT_EVIDENCE_OUT=evidence/test-manifest.json cargo test --locked -q -p audio-routing-graph --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_node_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-routing-graph --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_node_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-routing-graph --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_edge_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-routing-graph --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_edge_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-routing-graph --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_topo_step_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-routing-graph --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_topo_step_rejects_zero_indegree python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-routing-graph --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/advance_pdc_latency_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-routing-graph --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/advance_pdc_latency_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-routing-graph --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/compute_branch_delay_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-routing-graph --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/compute_branch_delay_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-routing-graph --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_automation_segment_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-routing-graph --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_automation_segment_rejects_zero_span python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-routing-graph --test warrant_evidence
WARRANT_EVIDENCE_FAULT=field-zero WARRANT_EVIDENCE_FILTER=/exhaustive/validate_work_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-routing-graph --test warrant_evidence
WARRANT_EVIDENCE_FAULT=missing-error WARRANT_EVIDENCE_FILTER=/exhaustive/validate_work_budget_matches_model python3 ../../../scripts/warrant_negctl.py -- cargo test --locked -q -p audio-routing-graph --test warrant_evidence
cargo run --locked -p coding_adventures_ca_assurance_report -- --check assurance_report.json --allow-unverified --profile audio-routing-graph --profile-kind transform
