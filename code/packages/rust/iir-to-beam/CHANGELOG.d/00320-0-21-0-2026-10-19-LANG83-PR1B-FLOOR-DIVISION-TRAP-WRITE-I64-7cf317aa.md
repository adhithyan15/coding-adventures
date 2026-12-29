## [0.21.0] — 2026-10-19 (LANG83 PR1b — floor division, `trap`, `write_i64`)

- **`i64_div_floor` / `i64_mod_floor`** ([LANG83](../../../specs/LANG83-iir-standard-operation-registry.md)): Erlang's
  `div`/`rem` truncate, raise a kind-less `badarith` for a zero divisor and
  never overflow (`MIN div -1` is the bignum 2^63), so both edges are tested
  with `is_eq_exact` first (`Trap.DivZero`; div `Trap.Overflow`; mod returns 0
  for any `b == -1`), then the floor fix-up is done with `is_eq_exact`/`is_lt`
  branches. The truncating remainder lives in a dedicated **anonymous**
  register (`FnMeta::floor_tmp`) allocated **below** `next_reg`, so it is a GC
  root at every `gc_bif` (a bignum `div`/`rem` can collect) and is
  nil-initialised by the prologue. A dest that aliases an operand stays
  correct. (Security review, LOW: the register was first keyed by the name
  `__lang83_floor_tmp` in `reg_map` and reused a user variable of that name,
  which the expansion then clobbered; it is no longer reachable from any IIR
  name — test `user_variable_named_like_the_floor_temp_is_not_clobbered`.)
- **`trap "<kind>"`** → `move {atom,'<kind>'} x0; call_ext erlang:error/1`.
  The error reason is the kind atom itself (LANG83 updated: no
  `{iir_trap, Kind}` tuple — this backend has no tuple-construction opcodes,
  and a registered kind atom is already unambiguous).
- **`write_i64`** → `io:format("~w", [X])`, the `print_i64` sequence without
  `~n`, through the same `io` server; listed with the other `call_ext`
  builtins in the live-across analysis.
- `op_support`: the four PR1b ops are `Lowered`; `write_i64` joins
  `CALL_BUILTIN_SUPPORTED_NAMES`.
- Tests (`tests/lang83_pr1b.rs`): with no local `erl`, the emitted instruction
  stream is **executed on a model** of the opcodes it uses (i128 arithmetic,
  Erlang truncating `div`/`rem`): full sign tables, `MIN / 1`, `MIN mod -1`,
  both traps, aliasing dest, and the GC-root property of the temp; plus
  `trap`'s kind atom and `write_i64`'s `"~w"` format. CI's BEAM column runs
  the real emulator.

