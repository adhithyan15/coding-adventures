## Unreleased — LANG83 A3 — host byte ops: registry entries

`host_read_byte` and `host_write_byte` join `STANDARD_OPS` (new `OpFamily::Host`, `optional_operand_types`). New `host_ops` module holds the instruction shape and type-hint rules (checked by `IIRModule::validate`) and the rewrite of a statically non-integer write into `trap "Trap.Type"`. New trap kind `Trap.Type` (id 8).

