## Unreleased - 2026-12-17 (#21478: `bool` values at function and global boundaries)

- A `bool` is an `i32` in a WASM signature, parameter and local, but a comparison
  over `i64`-modelled operands leaves its 0/1 widened in an `i64` local, and every
  global that is not `str`/`f32`/`f64` is `i64`. Four places met the wrong width and
  failed validation (`expected I32, found I64`), all fixed in `lower.rs`:
  - `ret` of a `bool` function wraps an `i64` local with `i32.wrap_i64`;
  - `call` wraps an `i64` argument bound for a `bool` parameter (new
    `callee_bool_params` table threaded to `emit_instr`);
  - `global_store` widens a `bool` (`i32`) value into the `i64` global and
    `global_load` wraps it back into a `bool` local;
  - `mov` of a `bool` local into a word-width slot (the short-circuit `&&`/`||`
    result) widens with `i64.extend_i32_u`.
- New `tests/bool_values.rs` runs each boundary on the real wasm runtime (bool
  return, bool parameter, bool static from a literal and from a comparison, and
  the `mov` widening); all four fail on the previous lowering.

