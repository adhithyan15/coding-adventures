# intel4004-backend

Intel 4004 backend for `jit-core` / `aot-core`.  Mirror of
`ge225-backend` / `aarch64-backend` for the **world's first
commercial microprocessor** (1971).

## What this crate is

- `Intel4004Backend` zero-sized struct implementing `Backend`.
- `compile` for function-local lowering and `compile_with_global_slots` for
  module-wide AOT global addressing.
- `pub enum BackendError` for diagnostic reporting.

## Covered CIR ops (v0.3.0)

| Family | Status |
|--------|--------|
| `const_*`, `ret_*`, `ret_void`, `mov_*` | ✓ |
| `add_u4` | `LD lhs; CLC; ADD rhs`, modulo 16 |
| `global_store`, `global_load` | 320-nibble RAM via DCL/FIM/SRC + WRM/RDM/WR0..3/RD0..3 |
| Anything else, including other arithmetic/comparisons/labels | `None` (graceful fallback) |

Each `add_u4` clears the 4004 carry input before `ADD`, so a preceding
overflow cannot change Nib's modulo-16 semantics. Wider additions remain
unsupported, and wide constants still fail with `ImmediateOutOfRange`.

## See also

- [`intel4004-encoder`](../intel4004-encoder)
- [`iir-to-intel4004`](../iir-to-intel4004) — deprecated predecessor
- [`HISTORICAL-ARCH-BACKEND-MIGRATION.md`](../../../specs/HISTORICAL-ARCH-BACKEND-MIGRATION.md)

## Port I/O (NIB00 N18)

`io_out port, value` and `io_in port` lower to `SRC` plus `WRR` / `WMP` / `RDR`
(ports 0 to 15 are ROM ports, 16 to 19 RAM output ports). A port function halts with
a jump to itself, so `compile_with_global_slots` takes the ROM address the code
will be placed at; `compile` assumes 0, and the `Backend` trait methods decline
port functions.
