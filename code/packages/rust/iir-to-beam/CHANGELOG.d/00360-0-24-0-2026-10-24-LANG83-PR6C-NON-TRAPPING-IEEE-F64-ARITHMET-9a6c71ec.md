## [0.24.0] — 2026-10-24 (LANG83 PR6c — non-trapping IEEE f64 arithmetic and `f64_signbit`)

- **`f64_signbit`** ([LANG83](../../../specs/LANG83-iir-standard-operation-registry.md) PR6c): `is_lt x, 0.0` → 1; else
  `is_eq_exact x, -0.0` → 1; else 0, against two literal-table floats (the
  pool interns by bits, so `0.0` and `-0.0` are distinct entries). Needs
  OTP 27, where `0.0 =:= -0.0` is false.
- **`f64_add` / `f64_sub` / `f64_mul` / `f64_div` / `f64_neg` are
  `Refused(NO_IEEE_SPECIALS)`**: an Erlang float has no ±Infinity or NaN and
  float arithmetic raises `badarith`, so the non-trapping contract cannot be
  met. `lang-aot` rejects them at compile time; `validate_for_beam` also
  lists them as unsupported.
- Tests pin the instruction stream and the refusals (structural; `erl` runs
  it in CI).

