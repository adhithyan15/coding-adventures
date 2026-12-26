## Unreleased - 2026-12-26 (nib: bool values keep their kind, #23700)

- **`!`, `bool` consts and `bool` statics now produce booleans, not the integers
  1 and 0.** The VM and the JIT compare tagged values, so `!a == true` was false
  there while compiled code said true. `!` emits `Operand::Bool` constants and `bool`-typed `mov`s, and
  a folded `const` or `static` declared `bool` is materialised through
  `folded_operand`. New unit test
  `not_bool_const_and_bool_static_materialise_as_bools`.
