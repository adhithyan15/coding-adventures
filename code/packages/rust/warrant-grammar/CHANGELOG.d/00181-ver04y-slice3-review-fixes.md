# VER04y slice 3 review fixes

No version bump (still 0.9.0, unreleased).

**Must fix**
- **A refinement on a parameter of a model a row names is refused** (`machine_signature`):
  W0815 for the `init`/`step`/`inv`/`out` models of a `machine`, W0816 for the
  `abs`/`inv`/`boundary`/`ext`/`done`/`obs` models of a claim. The message names the model and
  the parameter. VER04y Decision 8 (no assumption over inputs) and 4.2 (`step` is total) leave
  no room for it, and before it was accepted and dropped. Fixtures: `neg-w0815-*-refined-*`,
  `neg-w0816-*-model-with-refined-parameter`. Open question for the spec owner: the models those
  models call are not examined.
- **The `out` leaf-bit limit is pinned alone**: `the_out_leaf_bit_limit_is_pinned_on_its_own_64_65_128_129`
  uses a one-nibble `inputs` type and asserts "the result of `s_out`".

**Also fixed**
- Corpus pinning: every negative fixture has `-- phase: parse|check` (enforced against the phase
  the case really fails in) and a `-- message:` pin. A parse-phase pin is only the code, since
  the corpus runner sees the parser's code and not its text.
- `neg-w0816-steps-above-ceiling` is renamed `neg-w0816-steps-nine-over-default-limit` (it runs
  with the default limit 4); the ceiling (8) is tested in `steps_is_4_by_default_and_8_at_the_ceiling`
  because a fixture runs with default limits.
- `state S` with an `example S` in the same document is no longer "not a type" (types are
  resolved before the test-name check): `pos-state-type-shares-name-with-an-example`.
- `machine Bits:` is W0201; a `refines` claim sharing a name with a machine, model or type is
  W0201 (the claim name joins the module namespace; a later declaration of that name is refused).
- `set` requires exactly the field's type (`!=`, not `is_assignable_to`): a `Nat` into an `Int`
  field is W0301 (`neg-w0301-set-nat-into-int-field`).
- `MachineLimits::validate` runs before the `check_hardware_profile` walk
  (`bad_machine_limits_are_refused_before_the_declaration_walk` fails if the order is swapped).
- A record of 0 or over 32 fields and a tuple outside 2..=8 components, which only a hand-built
  AST can hold, are W0817 (`a_hand_built_aggregate_outside_the_arities_is_w0817`).
- Unit tests drive the `abs` evaluator on forms the typechecker would have refused first.

**Alias blow-up (pre-existing `resolve_type`, reachable from the checker).** A chain of aliases,
each an 8-tuple of the previous, is bounded by the existing work budget; no fix was needed.
The alias-cycle walk charges one unit per visit, so the 8^n expansion reaches the default
1,000,000-unit budget before any large tree is cloned: 7 levels check, 8 and deeper are W0602,
at about 0.2-0.6 s in a debug build in both `profile hardware` and `profile machine`
(`a_chain_of_eight_tuple_aliases_is_bounded_in_time_and_memory`).

**Security review: the depth guard was bypassed by the measure memo (fixed)**
- `ft_info` memoised a record's measure by name and returned it on a hit without checking
  the level it was reached at, so a record first measured shallow (a field of the root, or a
  whole state of another machine) was accepted again five or more levels deep. `flatten_into`
  then silently dropped the leaves below level 4, so the flat layout, and the completeness
  rule of `refines` built from it, saw a truncated state: a refusal that became an accept.
  A memo hit now refuses `level + depth > 4` (W0817, "nesting deeper than 4 levels"),
  `ft_check` refuses any measure deeper than 4, and `flatten_into` reports an incomplete
  walk, which `layout_of` refuses instead of returning a short layout.
  Tests: `a_record_measured_shallow_first_is_still_refused_when_it_is_used_too_deep` (both
  field orders, plus the depth-4 case whose layout holds every leaf) and
  `a_record_memoised_by_one_machine_is_measured_again_at_another_machines_depth`; both
  failed before the fix (machine `B`'s 4-bit state flattened to an empty layout).

**Recorded, not changed**
- Repeated `control` rows are merged (`pos-control-split-over-rows`); an owner question against
  5.4's "missing or repeated".
- `set<1+1>(s, e)` is parser W0001, not W0811, as `extract<1+1,0>` is
  (`neg-w0001-set-with-a-computed-static-argument` pins it).
- `CheckedRefines.inv` is `None` for both "absent" and "the implementation's own `inv`"; the
  `ext`/`done` defaults are implicit. Slice 6 must materialise them (doc comment on the field).
- The evaluator still says a valid machine document is "checked but not yet evaluated"
  (W0815/W0816); slice 4 replaces that.
- The spec's "a spec bit with no source" cannot be reached with wiring-only forms; the guard
  stays and its comment says why.
