# emu-cpu-rv32

RV32 privilege and trap-CSR state ([VOS-020](https://github.com/adhithyan15/coding-adventures/issues/23451),
EMU00 sections 4.0-4.1): the closed machine trap-cause vocabulary, M/U
modes, and the trap-CSR file with trap-entry/return transitions.

## Class

**M** (model adapter, EMU00 section 5): state moves by value and every
transition is total. The crate holds no heap, no `unsafe` and no
capability beyond memory.

## What PR#1 holds

- `Privilege` (`U`/`M`) with the `MPP` encoding.
- `TrapCause`: the closed machine cause set with `mcause` roundtrips.
- `CsrFile` (`mstatus`/`mtvec`/`mscratch`/`mepc`/`mcause`/`mtval`) with
  WARL writes, `trap_entry` (handler PC included) and `trap_return`.

## Follow-ups (same issue)

- The bus-generic `cpu_step` over `emu-core` (EMU00 4.1), M/U mode
  enforcement, and the `cpu_agrees` differential against the unchanged
  simulator.
