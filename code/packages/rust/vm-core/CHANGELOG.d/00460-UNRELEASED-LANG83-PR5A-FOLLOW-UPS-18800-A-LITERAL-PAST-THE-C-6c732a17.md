## Unreleased — LANG83 PR5a follow-ups (#18800) — a literal past the ceiling is refused at load

- New `VMError::InvalidModule { errors }` and load-time check `core::check_str_ceiling`, run by `VMCore::execute` and `execute_traced` after the frame-register check and before any instruction. A `str_const` longer than the module's string ceiling, or a `str_max_bytes` above `STR_MAX_BYTES`, is refused with `interpreter-ir`'s `StrTooLong` / `StrMaxBytes` messages, as every compiled column refuses it. Before, the VM ran such a module, and `str_len` of the literal returned 17 under a ceiling of 16.
- Tests: `a_literal_past_the_module_ceiling_is_refused_at_load` (nothing is printed before the refusal; fails without the check) and `display_invalid_module_lists_every_error`.

