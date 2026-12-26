## Unreleased — LANG83 PR5a follow-ups (#18800) — a literal past the ceiling is refused on every CLR path

- A `str_const` longer than the module's string ceiling (`StrTooLong`), or a `str_max_bytes` above `STR_MAX_BYTES` (`StrMaxBytes`), is refused as `IIRClrError::ValidationFailed` before anything is emitted, on all three entry points: `lower_iir_to_cil` (through `validate_iir_for_clr`), and `emit_il` (the real-CoreCLR `.il` path the CoreCLR column runs) and `lower_typed_scalars_to_cil`, which skip that validator and call the new crate-private `validate::check_str_ceiling`. The check is `interpreter-ir`'s shared `IIRModule::str_ceiling_errors`. Before, `emit_il` compiled the 17-byte literal of a ceiling-16 module.
- Test `a_literal_past_the_module_ceiling_is_refused_on_every_clr_path` (fails without the check).

