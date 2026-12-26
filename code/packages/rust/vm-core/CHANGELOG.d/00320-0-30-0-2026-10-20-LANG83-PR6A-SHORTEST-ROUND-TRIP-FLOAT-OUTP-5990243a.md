## [0.30.0] — 2026-10-20 (LANG83 PR6a — shortest round-trip float output)

- **New module `float_format`**: `python_repr`, `js_to_string`,
  `format_f64(x, FloatLayout)` and `shortest_digits`. The digits are the
  shortest decimal that reads back as exactly `x`, closest to `x`, and on an
  exact tie the even one; the layouts are Python `repr` (`1e+16`, `1.0`,
  `-0.0`, `inf`, `nan`) and JavaScript `Number#toString` (`10000000000000000`,
  `1`, `0`, `Infinity`, `NaN`).
- The digits come from Rust's own formatting: `{:e}` for the shortest digits,
  then Rust's exact `{:.1100e}` expansion to apply round-half-even. Rust's
  shortest mode rounds an exact tie **up** (`2^-25` → `…313e-8`, where Python
  and JavaScript print `…312e-08`). Against host `python3` that was 94 of
  535 432 values, every one a tie. With the correction the module agrees with
  `python3` on all 535 432 and with `node` on all 402 112.
- **Default builtins `write_f64_py` / `write_f64_js`** (LANG83 PR6a): they
  write through the same `stdout` handle as `write_i64`, with no newline. A
  non-float argument is a `TypeError`. `op_support` derives `Lowered` for both
  from the registry, so the VM column needs no table edit.

