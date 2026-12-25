# Changelog — intel4004-backend

## Unreleased - Nib port I/O built-ins (#22963)

- Lower `io_out` / `io_in` to `SRC` plus `WRR`, `WMP` (after `LDM 0; DCL`) or `RDR`. Ports 0 to 15 are ROM ports, 16 to 19 RAM output ports.
- A function that uses ports halts with a `JUN` to itself (the ordinary `JUN 0x000` restarts the program and would repeat the writes), reuses the registers of dead values, and spills a live accumulator value before clobbering it. Images of other functions are unchanged.
- New errors `PortOutOfRange` and `OutOfRom`.
- A one-operand `io_out` (print) does not make a port function and stays `UnsupportedOp`.
- **Breaking:** `compile_with_global_slots` takes the `origin` at which the code will be placed, so the port halt loop is right anywhere. `compile` assumes 0; the `Backend` trait methods decline port functions.
- A port function that binds a name again frees its old register.
- Tests: `tests/nib_ports.rs`.

## [Unreleased]

### Added

- Lower typed `add_u4` with `CLC; ADD` to preserve Nib's independent modulo-16
  operation semantics. Add Route-B source-to-simulator canaries for overflow,
  prior-carry clearing, constant return, and wide-immediate refusal.

## v0.2.0 — 2026-08-31 — Intel 4004 global RAM mapping

`global_store` and `global_load` now address the Intel 4004's complete
320-nibble RAM: 256 main-memory characters through `WRM`/`RDM`, followed by
64 status characters through `WR0..3`/`RD0..3`. Register pair P0 is reserved
as the `FIM`/`SRC` address bus only in functions that use RAM.

The new `compile_with_global_slots` entry point accepts a module-wide slot map,
so different functions agree on each global's bank/register/character address.

## v0.1.0 — 2026-06-03 — Phase 4 of historical-arch backend migration

Initial release.  Implements `jit_core::backend::Backend` for the
Intel 4004, consuming monomorphised CIR.  Mirror of `ge225-backend`
/ `aarch64-backend` in shape and intent.

### Added

- `Intel4004Backend` struct with `impl Backend`:
  - `name() -> "intel4004"`
  - `compile(&[CIRInstr]) -> Option<Vec<u8>>`
  - `compile_function(&FunctionContext, &[CIRInstr]) -> Option<Vec<u8>>`
  - `run(_, _)` panics with `"intel4004 backend is emit-only;
    load bytes into an Intel 4004 simulator to execute"`.
- `pub fn compile(ctx, cir) -> Result<Vec<u8>, BackendError>` —
  direct AOT entry point.
- `pub enum BackendError` with diagnostic variants for malformed and
  unsupported input, range errors, and exhausted registers.

### Covered CIR ops

`const_*`, `ret_*`, `ret_void`, `mov_*`.  Anything else returns
`None`.

### Byte-for-byte parity with iir-to-intel4004 v0.3.0

15 tests pin the same byte sequences (3-byte canonical ROM
`[0xD5, 0x40, 0x00]` for `const v=5; ret v`, etc.).

### Reference

- Spec: `code/specs/intel4004-backend.md`
- Migration plan: `code/specs/HISTORICAL-ARCH-BACKEND-MIGRATION.md`
