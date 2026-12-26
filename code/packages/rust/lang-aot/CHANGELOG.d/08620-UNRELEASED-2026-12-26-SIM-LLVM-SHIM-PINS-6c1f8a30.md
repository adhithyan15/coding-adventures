## UNRELEASED - 2026-12-26 - sim/llvm runtime pins

- `tests/llvm_ir_machine_shim_pins.rs` (moved from `llvm-ir-machine`) pins the
  runtime sources the machine's shims were read from. Every pinned file is in
  this crate or upstream of it, so a change to one reruns the pin.
- `BUILD` now runs that test and `llvm_ir_machine_differential`, which was
  missing from the list and so had not run in CI.
