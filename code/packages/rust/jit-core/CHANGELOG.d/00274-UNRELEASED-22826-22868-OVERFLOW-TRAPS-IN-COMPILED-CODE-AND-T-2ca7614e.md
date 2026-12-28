## Unreleased — #22826, #22868 — overflow traps in compiled code and the optimizer

- **Breaking:** `GenericCirJit`'s `add`/`sub`/`mul`/`div`/`neg` trap `Trap.Overflow` at i64 (and, through the new `CHECK_SIGNED` opcode, at `i8`/`i16`/`i32`), as vm-core does. The unsigned narrow widths use new `*_WRAP_I64` opcodes and still wrap.
- Fix (#22868): `CIROptimizer` folded `add`/`sub`/`mul` with wrapping arithmetic. An expression that would trap is now left unfolded. `shr` now folds as an arithmetic shift, matching the interpreter.
- Fix (#22868): dead-code elimination no longer deletes ops that may trap (checked arithmetic and shifts, integer `div`/`mod`, `array_get`/`array_set`, `alloc_array`, `alloc_bytes`, `load_byte`/`store_byte`, field access, `real_to_int_*`) or `call_closure`. New `CIRInstr::may_trap`.
- Fix: the operator builtins `+ - * /` are specialised to i64 ops even when the profile saw only narrow values; `add_u8` wrapped at 256 where the builtin does not.
- Fix: `GenericCirJit` ignored a VM's `u8_wrap` mode. New `Backend::supports_u8_wrap` (default `true`, `false` for `GenericCirJit`): `JITCore` then neither compiles nor runs cached code on a wrapping VM, and the interpreter runs it.
- Tests: `tests/overflow_trap.rs` (interpreter against compiled code) and new `optimizer` tests.
