## Unreleased — Nib `<<` and `>>` lower on LLVM (#21477)

- `shl` and `shr` join the supported ops (validator list and `lower_instr`), through
  the new `lower_shift`. The rule is NIB00 N4: shifts are logical, and a count of N
  (the type's width: `u4` 4, `u8` 8, `u16` 16, `u32` 32, `u64` 64) or more
  gives 0, never a wrapped count. The values live in `i64` slots, so the lowering
  is `icmp uge n, N`; `select` a safe count (so LLVM's poison-on-oversized-shift
  never happens); `shl`/`lshr`; `and` with the width mask; `select` 0 when the
  count was out of range. `255u8 << 4 = 240`, `9u4 << 1 = 2`, `0xF0u8 >> 4 = 15`,
  `1u8 << 8 = 0`. Only the unsigned hints `u4`/`u8`/`u16`/`u32`/`u64` are accepted: `i64` and every
  other hint are refused with `InvalidOperand` ("signed shift semantics differ across
  backends; not defined by NIB00 N4"), because WASM and the JVM disagree on signed
  shifts and NIB00 N4 only defines unsigned widths.
- Unlocks the Nib `hi` built-in (`shr` by 4) on LLVM as well.
- Tests: `shifts_validate_and_lower_with_count_guard_and_mask`,
  `shift_on_a_signed_or_unsupported_type_is_refused_not_guessed` (`i64` `shl` and `shr` both refused), and the 15-row
  `shifts_run_on_real_clang_with_nib00_semantics` (u4 and u8, masking, count at and
  above the width; skipped without `clang`).

