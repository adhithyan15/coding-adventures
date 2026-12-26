## [0.1.21] - 2026-09-01 (W34 fourth slice — cross-module canonical equivalence, epic closed)

Two new free functions supporting `wasm-runtime`'s cross-module
import-compatibility check (`code/specs/W34-wasm-gc-canonical-type-equivalence.md`,
final slice): the same real canonical algorithm the third slice wired
into WITHIN-module checks, now usable when the two sides of a comparison
live in two entirely separate `canonical_types` tables (one per
independently-validated module, no shared numbering at all).

- **`canonical_type_entries_equivalent(a: Option<&(Rc<CanonicalGroup>, u32)>, b: Option<&(Rc<CanonicalGroup>, u32)>) -> bool`**
  — the actual comparison logic factored out of `canonical_types_equivalent`
  (which now just extracts two entries from ONE table and delegates here),
  so it can also be called directly with two entries from two DIFFERENT
  tables. `Rc::ptr_eq` fast path first (hits whenever both entries came
  from the SAME `canonicalize_types` call, thanks to that function's own
  interning), full derived `PartialEq` fallback otherwise — identical
  contract and cost profile to the pre-existing function, just no longer
  hardcoded to a single-table shape. `None` on either side is
  conservatively `false`, never a wrong `true`.
- **`canonical_chain_reaches(type_subtyping, canonical_types, start_idx, target) -> bool`**
  — the cross-module counterpart to `nominal_subtype_chain`'s own
  termination check: climbs ONE module's own local `sub` chain, starting
  at `start_idx` (reflexively including it), checking each ancestor
  against an EXTERNAL `target` from a different module's own canonical
  table. Needed because real WASM func-import compatibility is a
  SUBTYPING relation, not plain equality — an export declared `(sub
  $parent (func))` must be importable at its own `$parent` type, not only
  at its exact declared type (`type-subtyping.wast`'s own `M6`/`M7`
  "Linking" cases). A declared supertype relationship is only ever
  meaningful within the module that declared it, so this walks exactly
  ONE module's table, never crossing between two modules' own `sub`
  chains. Same `MAX_SUBTYPE_CHAIN_HOPS` bound as `nominal_subtype_chain`,
  for the identical termination/complexity reason.
- 6 new unit tests: `canonical_type_entries_equivalent` compared across
  two genuinely separate `canonicalize_types` calls (both the isomorphic-
  positive and differently-positioned-negative cases, plus every `None`
  combination); `canonical_chain_reaches` climbing a real declared chain to
  reach an external target (both the zero-hop reflexive case and the
  one-hop climb), and correctly failing to match a genuinely unrelated
  target.

**Security review finding, fixed before push**: a dedicated security-review
sub-agent, briefed on the NEW trust boundary this slice opens (the first
time this epic compares two INDEPENDENTLY-ATTACKER-CONTROLLED modules'
type data against each other, rather than one module's own data against
itself), found a real HIGH-severity DoS — this epic's FOURTH consecutive
slice with a genuine finding in its own review. `MAX_CANONICAL_TREE_
WEIGHT` bounds any ONE `CanonicalGroup` tree's shape at construction time
(so any ONE full structural comparison is itself bounded), but nothing
bounded how many times a full, near-max-weight comparison could be
ATTEMPTED across an entire `wasm-runtime::instantiate()` call: the
cross-module case can never hit the `Rc::ptr_eq` fast path that makes the
WITHIN-module case cheap (two different modules' `canonicalize_types`
calls never intern into the same allocation), and an attacker who
controls both the importing and exporting module can multiply one
expensive-but-capped comparison by an arbitrary, byte-cheap import count
(each import declaration costs only a few bytes, unlike the expensive
type itself) — `imports × hops (≤1,000) × per-comparison cost
(≤1,000,000 nodes)`, each factor individually capped but their PRODUCT
unbounded.

Fixed by adding:
- **`CrossModuleComparisonBudget`** — a shared, mutable work counter
  (`MAX_CROSS_MODULE_CANONICAL_COMPARISON_BUDGET = 4_000_000`, `new()`/
  `with_budget(u64)`/`remaining()`), meant to be created ONCE per
  `wasm-runtime::instantiate()` call and threaded `&mut` through that
  call's ENTIRE import-resolution loop (not reset per import). `take(cost)`
  uses `checked_sub`, floors at zero (never wraps, never panics), and
  reports "out of budget" once exhausted.
- **`canonical_type_entries_equivalent_budgeted`** and seven private
  per-field/per-variant helper functions (`group_equal_budgeted`,
  `subtype_equal_budgeted`, `comp_type_equal_budgeted`, `field_type_
  equal_budgeted`, `storage_type_equal_budgeted`, `val_type_equal_
  budgeted`, `heap_ref_equal_budgeted`) — a hand-written, budget-aware
  structural-equality walk mirroring derived `PartialEq`'s exact recursive
  shape (every field, every enum variant, every `Vec` length-checked
  before zipping), but charging the shared budget one unit per node
  visited — checked BEFORE recursing into any child, so exhaustion can
  never be preceded by uncharged work — and bailing out to "not equal"
  (fail CLOSED, never a false accept) the instant it's exhausted, rather
  than continuing an unconditional full walk. `canonical_chain_reaches`
  (this slice's own new cross-module chain walk) and `wasm-execution`'s
  `HostFunction::canonically_matches` (see that crate's own CHANGELOG)
  both now take this budget.
- Existing WITHIN-module comparisons (`canonical_types_equivalent`,
  `nominal_subtype_chain`, `is_assignable`'s termination check) are
  UNCHANGED and keep using the unbudgeted comparison — the amplification
  this fix closes is specific to the cross-module, attacker-controlled-
  import-count case; within one module, triggering many genuinely-
  different expensive comparisons requires declaring that many expensive
  types, itself bounded by module size.
- A re-review confirmed the fix's completeness directly, not just its
  presence: every field/variant of `CanonicalGroup`'s tree is covered by
  the budgeted walk (checked against the real struct/enum definitions,
  not assumed from the design), budget-before-work ordering holds in all
  seven helper functions, `Rc::ptr_eq`'s fast path can never fire
  incorrectly across two different modules' allocations, and the budget
  arithmetic has no overflow/panic/divide-by-zero path.
- New regression test `cross_module_comparison_budget_exhausts_and_fails_
  closed`: proves the budget genuinely exhausts and fails closed using a
  small custom budget (`with_budget(20)`), not by actually spending
  millions of real iterations — confirms both those two genuinely-
  different types stay correctly rejected throughout, and that a
  genuinely-equivalent (but not `Rc`-identical) pair is CONSERVATIVELY
  rejected once the budget runs out, proving the fail-closed direction
  applies even to real matches, not only mismatches.

Full 257-file conformance baseline re-confirmed byte-for-byte identical
before and after this fix, since it changes worst-case performance only,
never behavior.

