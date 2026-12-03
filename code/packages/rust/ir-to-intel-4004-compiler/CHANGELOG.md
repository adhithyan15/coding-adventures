# Changelog

## Unreleased

### Fixed

- `ADD` and `ADD_IMM` now emit `CLC` first. The 4004 adds the carry flag into `ADD`, so a carry left by an earlier overflow corrupted later, unrelated additions. (The other Nib to 4004 lowering bugs fixed in the Python, TypeScript and Go lanes do not apply here: this lane does not lower `SUB`, comparisons or `AND` yet.)

- `AND_IMM` lowers when its mask covers the whole nibble (15 and 255, the masks
  `+%` emits): empty for `dst == src`, otherwise `LD`/`XCH`. Other masks are an
  error.
- Fail closed: an opcode with no lowering is now an error, not an assembly
  comment (a comment assembled and silently computed the wrong thing). `NOP`
  and `COMMENT` now lower. Added a table-driven test that every IR op either
  lowers to a real instruction or errors.

- Lower `SUB` (CLC first), `CMP_LT`, `CMP_GT`, `CMP_EQ` and `CMP_NE` to real
  0/1 values, using the fixed sequences from the Python lane (`CMC; TCC` for
  `<`, never `TCS`; `CMA; IAC; TCC` for `==`).
- A virtual register above v12 is a compile error (R13-R15 are scratch).

- Lower `AND` (and `AND_IMM` with any mask) to a branch-free bit-serial
  RAL/TCC/ADD sequence: the 4004 has no `AND` instruction. Lower `BRANCH_Z` /
  `BRANCH_NZ` to `LD; JCN`. They used to be validated and then emitted as comments.

## [0.2.0] — 2026-04-29

### Added

- **LANG20 `Intel4004CodeGenerator`** — new `codegen` module implementing
  `CodeGenerator<IrProgram, String>` from `codegen-core`.
  - `name()` → `"intel4004"`
  - `validate(ir)` — runs the `IrToIntel4004Compiler` validator; returns errors as `Vec<String>`
  - `generate(ir)` → Intel 4004 assembly text string (panics on invalid IR)
  - 8 unit tests + 1 doc-test

### Changed

- Added `codegen-core` to `[dependencies]` to enable the `CodeGenerator` trait implementation.

## [0.1.0]

- Initial Rust port of the Intel 4004 backend compiler.
