## Unreleased — Assembler

- Add `Assembler`, which builds BVM1 modules from `board_vm_ir::Op` values and named labels. Branches are resolved to signed 8-bit offsets in a second pass; a branch that does not fit is an error rather than a silent wrap. `finish` writes the module header and validates the result with `board_vm_ir::validate`, so every module it returns has already passed the VM's own checks.
