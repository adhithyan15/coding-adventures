# build-tool: deps=rust/warrant-grammar
# needs-toolchain: python
python3 ../../../fixtures/board-vm/protocol/v1/reference.py --check
# BVM-VER-01: independent fixture and generator drift checks.
python3 ../../../specs/fixtures/board-vm-crc16-v1/generate.py --check
cargo run --locked -q -p coding_adventures_warrant_grammar --example gen_evidence -- --check board-vm-protocol
# CI-S16 at package level (issue #21974): no allowlisted monkey patches
# remain in this package, and this scoped run keeps it that way.
python3 ../../../scripts/monkey_patch_policy.py check --only code/packages/rust/board-vm-protocol
# Existing handwritten corpus tests are seed evidence alongside the new adopter.
cargo test --locked -p board-vm-protocol -- --nocapture
# Run the normal CLI with an absent temp output and compare its raw bytes to
# the committed exact-head source-bound manifest; never rewrite the receipt.
python3 ../../../scripts/run_board_vm_crc_evidence.py
# The existing judge requires the named published example failure.
WARRANT_EVIDENCE_FAULT=flip-result-bit WARRANT_EVIDENCE_FILTER=/example/crc16_check python3 ../../../scripts/warrant_negctl.py --expect-failure-id warrant/board_vm_protocol/example/crc16_check -- cargo test --locked -q -p board-vm-protocol --test warrant_evidence -- --nocapture
python3 -B ../../../specs/fixtures/board-vm-crc16-v1/test_generate.py
python3 ../../../scripts/test_run_board_vm_crc_evidence.py
python3 ../../../scripts/test_board_vm_crc_mutant.py
python3 ../../../scripts/tests/test_warrant_negctl.py
