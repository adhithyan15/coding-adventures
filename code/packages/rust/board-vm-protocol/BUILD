python3 ../../../fixtures/board-vm/protocol/v1/reference.py --check
# BVM-VER-01: independent fixture and generator drift checks.
python3 ../../../specs/fixtures/board-vm-crc16-v1/generate.py --check
cargo run --locked -q -p coding_adventures_warrant_grammar --example gen_evidence -- --check board-vm-protocol
# Existing handwritten corpus tests are seed evidence alongside the new adopter.
cargo test --locked -p board-vm-protocol -- --nocapture
# Run and record the source-bound harness. In the committed tree this must match
# the reviewed exact-head manifest, including the production source hash.
WARRANT_EVIDENCE_OUT=evidence/test-manifest.json cargo test --locked -q -p board-vm-protocol --test warrant_evidence
# The existing judge requires the named published example failure.
WARRANT_EVIDENCE_FAULT=flip-result-bit WARRANT_EVIDENCE_FILTER=/example/crc16_check python3 ../../../scripts/warrant_negctl.py --expect-failure-id warrant/board_vm_protocol/example/crc16_check -- cargo test --locked -q -p board-vm-protocol --test warrant_evidence -- --nocapture
python3 ../../../specs/fixtures/board-vm-crc16-v1/test_generate.py
python3 ../../../scripts/test_board_vm_crc_mutant.py
python3 ../../../scripts/check_board_vm_crc_mutant.py --check
git diff --exit-code HEAD -- evidence/test-manifest.json
