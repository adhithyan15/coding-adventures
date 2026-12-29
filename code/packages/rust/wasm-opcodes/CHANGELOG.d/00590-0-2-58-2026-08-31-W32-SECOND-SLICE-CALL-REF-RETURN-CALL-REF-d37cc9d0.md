## [0.2.58] - 2026-08-31 - W32 second slice: call_ref / return_call_ref

### Added

- `call_ref` (`0x14`, one `typeidx` immediate) and `return_call_ref`
  (`0x15`, same shape) — function-references proposal, opcode bytes and
  immediate independently verified against WebAssembly/function-
  references's own `Overview.md` binary-encoding table. Needed to make
  `call_ref.wast`/`return_call_ref.wast` vendorable now that non-null
  concrete function references exist to type their operands/results (see
  `code/specs/W32-wasm-non-null-concrete-reference-types.md`).

