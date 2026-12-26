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

## Returning

Every `ret` lowers to `HLT` (`0x01`), the halt of the repository's 4004
simulators. `call` is not lowered, so only the entry function runs and its
return ends the program. The real 4004 has no HLT, so an image burned to
hardware does not stop there. Once calls are lowered, a non-entry `ret` must
become `BBL`.

## See also

- [`intel4004-encoder`](../intel4004-encoder)
- [`iir-to-intel4004`](../iir-to-intel4004) — deprecated predecessor
- [`HISTORICAL-ARCH-BACKEND-MIGRATION.md`](../../../specs/HISTORICAL-ARCH-BACKEND-MIGRATION.md)
