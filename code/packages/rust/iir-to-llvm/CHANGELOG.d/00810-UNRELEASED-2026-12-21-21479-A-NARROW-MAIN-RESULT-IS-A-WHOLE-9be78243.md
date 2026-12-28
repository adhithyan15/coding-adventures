## Unreleased - 2026-12-21 (#21479: a narrow `main` result is a whole C `int` exit status)

- The program's C entry `main` with a result narrower than a C `int` (`bool`, `u4`,
  `u8`, `u16`, `i8`, `i16`) now has its body emitted as an internal
  `@__iir_c_entry_main`, and the exported `main` is an `i32` wrapper that calls it
  and widens the result with an explicit `zext` (`bool` and the unsigned widths) or
  `sext` (the signed widths). The C start-up code reads all 32 bits of `main`'s
  result as the exit status, and x86-64 does not make a callee extend a narrow
  result, so `define i1 @main() { ret i1 true }` was `movb $1, %al` with whatever
  was left in the upper bits of `eax`. Linux keeps only the low 8 bits of an exit
  status, so it passed there; Windows reported all 32 bits.
- A `zeroext`/`signext` return attribute (this entry's first version) is not
  enough: off Darwin, LLVM's x86 back end widens such a result only to 8 bits, so
  Windows still saw garbage (`got 1827912449`). The wrapper widens in IR instead.
- A call to `main` from inside the program goes to the body (new `FnSig::symbol`),
  so it still sees the narrow value. Only the C entry changes: an entry under
  another name, a `main` that is not the entry (it is `internal`), and a library
  (no entry point) keep their declared ABI. New helpers `is_c_entry` and
  `c_main_return_extension`; `lower_function` takes a `c_entry` flag.
- Tests (`tests/test_backend.rs`): `c_entry_main_zero_extends_a_bool_or_unsigned_result`,
  `c_entry_main_sign_extends_a_signed_narrow_result`,
  `c_entry_main_of_c_int_width_or_wider_is_not_wrapped`,
  `a_call_to_a_wrapped_main_targets_the_body`, `only_the_c_entry_main_is_wrapped`,
  and `wrapped_main_widens_eax_in_windows_machine_code` (compiles for
  `x86_64-pc-windows-msvc` with `llc` and checks the exported `main` widens `eax`;
  skipped if `llc` is absent).

