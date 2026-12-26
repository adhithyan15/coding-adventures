## Unreleased — LANG83 PR5a follow-ups (#18800) — a literal past the ceiling is refused, a join past it is not interned

- `validate_for_llvm` (and so `lower_iir_to_llvm`) refuses a `str_const` longer than the module's string ceiling (`StrTooLong`) and a `str_max_bytes` above `STR_MAX_BYTES` (`StrMaxBytes`), through `interpreter-ir`'s shared `IIRModule::str_ceiling_errors`. Before, nothing called `IIRModule::validate` on the way here, so a 17-byte literal in a module whose ceiling is 16 compiled.
- Test `a_literal_past_the_module_ceiling_is_refused_at_compile_time` (fails without the check).
- **The literal pre-pass stops at the ceiling** (item 4). `collect_string_literals` interned every join of two known literals, so the 17-byte value `lower_str_concat` refused to fold under a ceiling of 16 was still emitted as a `[17 x i8]` constant, and a chain of `d = d ++ d` doubled in the compiler (twenty doublings of 8 bytes: about 16 MiB of constants). It now applies `lower_str_concat`'s own condition, `len a + len b <= str_ceiling()`, and forgets the destination's value past it.
- Test `a_literal_join_past_the_ceiling_is_not_interned` (fails without the fix).
- Comments (item 5): the `@__twig_str_concat` declaration's comment and `runtime_str_concat_lowers_to_twig_str_concat_call`'s doc name the third argument, the module's string ceiling (they still described two). Comment only.
- Test `a_rewritten_string_variable_never_reads_its_stale_literal` pins that the WASM fail-open the security review found cannot happen here: a non-`str`-hinted `str_const` is refused, and a rewritten destination's concat past the ceiling is a run-time call whose length is read at run time. It is a guard and also passes without changes.

