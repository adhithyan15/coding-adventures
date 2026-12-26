## Unreleased — LANG83 A3 — host byte ops: refused by the generic JIT

`host_read_byte` / `host_write_byte` are `Refused(INTERPRETER_TIER_ONLY)`: the JIT holds no capability, so such functions run on the vm-core tier. Both are impure to the optimiser.

