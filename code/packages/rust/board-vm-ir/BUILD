# needs-toolchain: python
# build-tool: deps=rust/warrant-grammar
python ../../../specs/fixtures/board-vm-ir-v1/generate.py --check
cargo run --locked -q -p coding_adventures_warrant_grammar --example gen_evidence -- --check board-vm-ir
# CI-S16 at package level (issue #21974): no allowlisted monkey patches
# remain in this package, and this scoped run keeps it that way.
python3 ../../../scripts/monkey_patch_policy.py check --only code/packages/rust/board-vm-ir
cargo test --locked -p board-vm-ir -- --nocapture
python ../../../scripts/run_board_vm_ir_evidence.py
WARRANT_EVIDENCE_FAULT=flip-result-bit WARRANT_EVIDENCE_FILTER=/example/narrow_call python3 ../../../scripts/warrant_negctl.py --expect-failure-id warrant/board_vm_ir/example/narrow_call -- cargo test --locked -q -p board-vm-ir --test warrant_evidence -- --nocapture
python ../../../specs/fixtures/board-vm-ir-v1/test_generate.py
python ../../../scripts/test_run_board_vm_ir_evidence.py
python ../../../scripts/test_board_vm_ir_mutant.py
python ../../../scripts/check_board_vm_ir_mutant.py --check
python ../../../scripts/tests/test_warrant_negctl.py
