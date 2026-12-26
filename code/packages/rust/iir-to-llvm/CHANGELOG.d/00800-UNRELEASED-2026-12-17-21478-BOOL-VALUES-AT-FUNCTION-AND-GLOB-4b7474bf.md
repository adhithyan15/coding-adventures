## Unreleased - 2026-12-17 (#21478: `bool` values at function and global boundaries)

- A `bool` return, a `bool` parameter and a `bool` module global are LLVM `i1`, but a
  comparison also keeps a word-width `i64` 0/1 (the `zext`), and `ret`, `call`
  arguments and `global_store` used that `i64`. clang rejected `ret i1 %v` of an
  `i64` ("value doesn't match function result type 'i1'"). New helper
  `bool_operand_as_i1` hands each of those boundaries the `i1` twin (`env_i1`), or,
  for a plain `i64`, an `icmp ne i64 v, 0`.
- `global_load` of an `i1` global now records its `i1` form, so a branch on it is
  `br i1 %g` rather than the invalid `icmp ne i64 %g, 0`.
- A word-width `mov` of a bare `i1` (a `bool` call result as a short-circuit `&&`
  operand) widens it with `zext i1 .. to i64` before it reaches an `i64` slot.
- Tests (`tests/test_backend.rs`): `bool_return_of_a_comparison_returns_the_i1_form`,
  `bool_return_of_a_plain_i64_value_is_compared_against_zero`,
  `bool_parameter_receives_the_i1_form_of_a_comparison_argument`,
  `bool_global_is_loaded_and_stored_as_i1`,
  `word_width_mov_of_a_bool_call_result_widens_the_i1`.

