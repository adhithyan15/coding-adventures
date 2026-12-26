## Unreleased — 2026-12-26 — flat `.bin` images start in `main` (#23023)

### Fixed

- **A silent wrong result.** The flat `.bin` targets concatenated functions in
  declaration order. A flat image starts at byte 0 and Twig declares `main`
  last, so `(define (f) 7) 42` answered 7: the CPU ran `f`. Affected: 4004,
  8008, 8080, 8051, 8086, Z80, 6502, 68000, MIPS R2000, SPARC V8, ARM1, ARMv7,
  GE-225 and IBM 704. RV32I already linked the entry first and was not
  affected. On the Z80, whose `JP` is absolute from the start of its function,
  this also broke `main`'s own branches.
- The ARMv7 documentation and CLI help point to `arm7tdmi-simulator`;
  `arm-simulator` has no `BX`.

### Added

- `lower_iir_to_flat_image(&IIRModule, FlatTarget)` returns a `FlatImage` with
  the bytes, the entry offset and each function's offset. The
  `compile_file_to_*_bin` entry points for these targets use it. A module whose
  `entry_point` names no function (LANG107 V02), or with several functions and
  no `main`, is refused with `LangAotError::MissingEntryPoint`.
- The new `flat-image-conformance` crate runs a two-function module on each
  target's simulator, apart from this crate's own suite. GE-225 is checked for layout only, because its simulator
  cannot run the encoder's output.
