## 0.14.0 - 2026-09-15 - call_closure liveness fix + mov ref<LispyPair> validator fix (VM-041)

**Fixed a confirmed silent-data-corruption bug (VM-D035):** `"call_closure"`
lowers to TWO `call_ext` instructions (`erlang:'++'/2` to build the combined
`caps ++ args` list, then `erlang:apply/3` to dispatch). Neither call was
wrapped in `save_live_across_imported_call!`/
`restore_live_across_imported_call!`, even though `call_closure` was already
listed in the `live_across` liveness match (the surrounding comment even
named the exact bug class, VM-D029, already fixed once for the six
`:atomics` ops). A `call_ext` clobbers every X-register; any SSA variable
live across a `call_closure` invocation had its value silently destroyed —
a wrong VALUE, not a crash — rather than raising an error. This was
CURRENTLY DORMANT before this release: no `lang_matrix.rs` row exercising
`call_closure` declared `Beam` yet.

- Both `call_ext` emissions in the `"call_closure"` lowering arm
  (`src/lower.rs`) are now wrapped in a SINGLE `save_live_across_imported_call!`
  / `restore_live_across_imported_call!` pair spanning both calls — the same
  pattern the `array_set` (f64/ets) arm already uses for its own two-call
  sequence (`list_to_tuple` then `ets:insert`). The call result is moved out
  of `x0` into the destination register BEFORE the restore runs (mirroring
  `alloc_array`'s ordering), since restore can write back into `x0` itself.
- New real-`erl` regression test,
  `test_98_real_erl_call_closure_survives_live_across_call`: a variable
  defined before `call_closure` and used after it is allocated `x0` — the
  exact register the closure dispatch's internal `caps -> x0` move clobbers
  first — and the test proves it survives with the correct value. Confirmed
  the test fails (`14` instead of the correct `106`) when the fix is
  reverted, proving the test actually exercises the bug.

**Also relaxed the validator to accept `"mov"` with a `ref<...>` type_hint**
(VM-041 discovery, made while probing Twig's `match`/`union` rows): Twig's
`if`/`match` codegen (`twig-ir-compiler::compiler.rs`'s `emit_move`) merges
each branch's result into one mutable "phi" variable via a typed `mov`,
using the SOURCE value's own inferred type as the `mov`'s type_hint. When a
branch's value is a cons cell (a `union` variant constructor's result, or
anything that started as `box`/`unbox` — which `lang-aot`'s
`concretize_scalar_any_for_beam` renames to `mov` without touching
type_hint), that type_hint is `ref<LispyPair>`, not a scalar — but the
validator rejected every `mov` with any `ref<...>` type_hint outright, even
though `lower.rs`'s `"mov"` arm already lowers it correctly for ANY
type_hint (an unconditional `{operand} -> {x,rd}` move, agnostic to what the
register holds). Added `"mov"` to the ref<...> accepted-ops match, mirroring
the existing `"str"` type_hint exception already there. Proven correct (not
just accepted) by a new real-`erl` test,
`test_99_real_erl_mov_ref_lispy_pair_lowers_correctly`, which merges two
cons cells built in the two arms of an `if` through the exact
mutually-exclusive two-`mov` pattern `emit_move` produces, and reads back the
correct one. This fix alone does NOT promote Twig's `match`/`union` corpus
rows — they hit a SEPARATE, deeper, still-open gap (the `alloc`+2×
`field_store` → `put_list` fusion only recognizes the three instructions
immediately adjacent; the union-variant constructor interleaves a `mov`
between them) — see `code/specs/LANG-VM-NON-ALGOL-BACKLOG.md`'s "VM-041"
section.

Suite: 102 unit/integration tests + 5 doc tests pass (up from 100 + 5),
including the two new tests above. All-target Clippy with warnings denied
is clean.

