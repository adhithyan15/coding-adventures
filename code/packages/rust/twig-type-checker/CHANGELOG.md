# Changelog — twig-type-checker

## Unreleased — TW06c finite parsed-guard Warrant binding

### Tests

- Bind actual facts from 242 parsed strict-source guard fixtures to the existing
  unchanged Warrant consequence kernel over all 49 environments in the declared
  two-variable domain. Check exact source shape, independent branch/predicate
  semantics, conservative no-fact rows and nonvacuous evaluation totals.
- Add actual checker sink controls for atomic/conjunction/nested-negation facts
  and conservative false-conjunction, shadowed-builtin and opaque-child cases.
- Check the actual Warrant kernel truth table and hold one independently false
  consequence fixed across wrong-input and checked constant-true model controls.
- This is finite test evidence, not new guard syntax, a production proof API,
  unbounded soundness, complete source admission or coverage qualification.


## Unreleased — TW06b bounded return obligations

### Added

- Explicit function return annotations check the final body expression using
  bounded literal and same-frame formal evidence. Strict mode refuses unsafe
  and unknown outcomes; lenient mode diagnoses known unsafe outcomes while
  preserving acceptance. Lowercase `any` opts out.
- Known non-integer results under integer range or membership annotations are
  classified as unsafe; unknown integer range facts remain unknown.
- Return diagnostics retain parser-provided final-expression positions, including
  compound expressions and string literals.

### Tests

- Added checked Warrant policy evaluation over all 18 valid Boolean encodings,
  explicit rejection of 14 invalid encodings, and actual parsed-source checker
  binding for finite literal/range/member/kind cases in every mode. Wrong-input
  and parsed constant-true model controls preserve the same refused record.
- Added parsed-source coverage for return annotation retention, mode behavior,
  range and membership boundaries, parameter identity, duplicate names,
  opaque annotations, and known wrong-kind values.

## Unreleased — LANG86 same-program direct-call base-kind checks

### Added

- Same-program direct calls compare argument kinds with non-refined annotated
  formals. Known mismatches diagnose; `Any` actuals at concrete formals follow
  LANG49's strict error / lenient warning boundary policy. Explicit `Any` and
  unannotated formals opt out; refined formals remain on the TW05-C proof path.
- Parameter contracts follow the final top-level binding. Lexical shadowing and
  replacement by generated record/union type names, constructors, predicates,
  or accessors cannot inherit stale base-kind or refinement metadata.

### Tests

- Parsed-source tests cover known positive/negative cases, `Any` policies,
  refinement delegation, lexical shadowing, generated-name collisions,
  redefinitions, arity, builtin/special-form dispatch, and lenient diagnostics.

## Unreleased — #20996 compound-guard branch facts

### Fixed

- The false branch no longer receives negations of every true-branch fact.
  Built-in integer comparisons derive exact atomic complements independently;
  the initial analysis leaves compound false branches unnarrowed and makes
  nested `not` swap branch facts only for fully admitted guards.
- Unknown, malformed, shadowed or unsupported children now stop compound
  fact extraction, preserving the existing conservative behavior at opaque
  boundaries.

### Tests

- Added strict-source regressions for the false-`and` counterexample and valid
  atomic/nested-`not` controls, plus an independent finite-domain evaluator
  that checks every emitted branch fact.

## Unreleased — #18474 security review: bounded diagnostics

### Fixed

- **A non-exhaustive `match` listed every unmatched variant.** On a union
  of ~60,000 variants each match formatted ~600 KB, and ~50,000 matches
  asked for ~33 GB of messages before any compile budget applied. The
  message now names at most 8 variants, then "… and K more". The count
  takes one pass with no allocation, and the check is skipped once
  diagnostics are closed.
- **Diagnostics were unbounded.** Every diagnostic (unresolved name, arity,
  refinement, exhaustiveness) now goes through
  `type_checker_protocol::bounded::push_bounded`: at most 256 kept, 4 KiB
  each, 512 KiB in all, then one truncation note.

### Tests

- `tests/diagnostics.rs`: 8 missing variants are all named and 9 are
  summarised; exactly 256 diagnostics are kept and 257 add one note, for
  exhaustiveness and for unresolved names, through both `check_program`
  and `type_check_source`'s grammar checker; 20,000 variants × 5,000
  matches stay within the 512 KiB byte cap.

## Unreleased — #18474 security review: generated-name budget before Pass 1

### Fixed

- **`register_record` / `register_union` formatted one `name-field` global
  per field with no limit**, so a long record name times many fields was
  tens of GB of names. A `Program` from `twig_parser::extract_program` is
  now refused there; `check_program` and `check_program_with_globals` also
  run `twig_parser::check_generated_names` before Pass 1, for a `Program`
  built some other way. A refusal is one error with `ok: false` in every
  mode, since the checker never looked at the program.

### Tests

- `tests/generated_names.rs`: a hand-built program over the budget is
  refused by both entry points with no accessor registered; one under it is
  checked as before.

## Unreleased — tests no longer assert a false proof (LANG24 LIA soundness)

### Changed

- **Four narrowing tests asserted that `(if (< x 128) (ascii-info x) 0)`
  proves `ascii-info`'s `[0, 128)` for a plain `int` x.** It does not:
  `x = -1` passes the guard. The tests passed only because
  `constraint-engine`'s LIA tactic never tried negative values and answered
  UNSAT. With that fixed, the checker correctly reports the counterexample
  `-1`. The tests keep their intent (narrowing through the builtin `<` /
  `not` proves the call; a user-defined one does not) with a non-negative
  `(x : (Int 0 1000))`, where the proof is real. A new test,
  `narrowing_one_bound_does_not_prove_the_other`, pins the plain-`int`
  case as an error.

## Unreleased — #18438: a user definition shadows a builtin

### Fixed

- **`if`-guard narrowing trusted a comparison by its name.**
  `extract_narrowing_facts` read `(< x 128)` as "x < 128" whatever `<` was.
  After `(define (< a b) #t)`, or inside `(lambda (<) …)`, the guard calls
  some other function, and narrowing on it "proved" refinements the program
  breaks. `infer_if` now narrows through a comparison or `not` only when
  the name is not lexically bound and `TypeEnv::resolves_to_builtin` says
  it is still the builtin. The IR compiler uses the same rule.
- **`and` / `or` are syntax.** `infer_apply` no longer looks up a user
  `and` / `or` for a call: the IR compiler always lowers `(and …)` inline,
  so a user `(define (and a b) …)` no longer makes `(and a b c)` an arity
  error.
- **A union's type name does not shadow a builtin.** Found in the
  security review of the first version of this change. `register_union`
  marked the union *type* name as a user definition, but the IR compiler
  generates no function of that name. So after `(union not (A) (B))`, the
  guard `(not (>= x 128))` stopped narrowing, and strict mode reported a
  false refinement error, while the IR still runs the builtin `not`. The type name
  now goes into `globals` and `unions` only. Variant constructors,
  predicates and accessors still shadow. Test:
  `union_type_name_does_not_shadow_a_builtin`. It failed before the fix.
- **Imported definitions shadow builtins.** `check_program_with_globals`
  used to skip an imported name that was also a builtin, so an imported `<`
  kept the builtin's kind. It now binds every imported global. The IR
  compiler `call`s that import, so its kind is the one that applies.
  `extract_module_exports` leaves out a builtin that a module re-exports
  without defining it.

### Added

- `TypeEnv::resolves_to_builtin(name)`. It needs a private `user_defined`
  set that `bind_global` and record / union registration fill: a builtin
  and a user value both have kind `Any`, so `globals` cannot tell them
  apart. The builtin names are now the module constant `BUILTIN_NAMES`.
- `narrowing::extract_narrowing_facts_where(guard, is_builtin)`.
  `extract_narrowing_facts` keeps its signature and trusts every name.

### Tests

- New: `narrowing_ignores_a_user_defined_comparison`,
  `narrowing_ignores_a_user_defined_not`,
  `narrowing_ignores_a_lexically_bound_comparison`,
  `imported_definition_named_like_a_builtin_shadows_it`,
  `exports_leave_out_builtins_the_module_did_not_define` and
  `and_or_stay_special_forms_when_defined` all failed before the fix.
  `user_function_named_like_a_builtin_has_its_own_arity` passed before
  too. `shadowed_comparison_or_not_produces_no_facts` is a unit test of
  `extract_narrowing_facts_where`.
- The TW05-C prelude `ascii_info_prelude` no longer defines stub
  `<`, `<=`, `>`, `>=` and `and` functions. They dated from before builtins
  were registered, and under this rule they would shadow the builtins the
  narrowing tests rely on.

## Unreleased — #18435: shadowed callees are not refinement-checked

### Fixed

- `infer_apply` looked up `env.fn_param_refinements` by the callee's name
  alone. So in `(define (g ascii-info) (ascii-info 200))`, the *parameter*
  `ascii-info` was checked against the global `ascii-info`'s `(Int 0 128)`
  contract, which is a false refinement error in strict mode. The lookup now
  runs only when the callee name is not bound in the local `ScopeStack`. The
  arity check already resolved scope-first. A new test,
  `arity_check_uses_the_shadowing_local`, guards that.
- **Follow-up: an `if` guard no longer disables the check.** `infer_if`
  narrows guard variables found in locals *or* globals, and binds them in a
  scope frame. The first version of the fix asked `scope.lookup`, so a
  narrowed global counted as a shadowing local. In
  `(define (g) (if (and #f (< ascii-info 1)) 0 (ascii-info 200)))`, strict
  mode then accepted the out-of-range call. `ScopeStack` now marks those
  frames with the new `push_narrowing_frame`. The new
  `is_lexically_bound` skips them, and the refinement guard uses it. The
  new test is
  `call_site_refinement_still_checks_a_global_narrowed_by_an_if_guard`.

## 0.10.0 - Unreleased - LANG84: type-check a parse tree

### Added

- **`check_cst_with_globals(cst, mode_override, extra_globals)`** takes the
  `program` `GrammarASTNode` from `twig_parser::parse_to_ast` and returns the
  same `TypeCheckResult<TypedProgram>` as `check_program_with_globals`. With an
  empty `extra_globals` map, that is the same result as `check_program`.
  `twig-ir-compiler` 0.46 uses it for its TW05-B gate. LANG84 decision 6
  forbids the IIR compiler from lifting the CST into `twig_parser::Program`,
  so the compiler passes this crate the CST and reads back only the `ok` flag
  and the diagnostics, which are keyed by `(line, column)`. The checker itself
  still lifts the tree with `twig_parser::extract_program` and runs on its own
  typed AST. Whether TW05-B should walk the CST is LANG84 open question 2. A
  tree that is not a well-formed Twig `program` returns the extractor's
  `TwigParseError`.

## [0.9.0] — 2026-05-17

### Added (LANG71 — TW05-P Part 2: Multi-Module Import Propagation)

- **`extract_module_exports(program, env) -> HashMap<String, TwigKind>`** —
  new public function that returns only the names listed in a module's
  `(export …)` clause, looked up from its already-built `TypeEnv`.  Used to
  build the seed map for `check_program_with_globals`.

- **`check_program_with_globals(program, mode_override, extra_globals)`** —
  new public function identical to `check_program` except that `extra_globals`
  is merged into the `TypeEnv` *before* Pass 1 (`collect_forms`).  Names
  defined inside the module shadow pre-seeded entries.  Enables callers to
  propagate exported names from already-checked dependency modules into the
  type environment of the importing module.

- **`tw05p2_tests`** — 5 new integration tests that load the actual `.tw`
  sources via `include_str!`, build the import graph bottom-up, and verify
  strict-mode passes for all five remaining lenient modules:
  - `lexer_tw_strict_with_imported_globals`
  - `cst_parser_tw_strict_with_imported_globals`
  - `parser_tw_strict_with_imported_globals`
  - `emit_tw_strict_with_imported_globals`
  - `main_tw_strict_with_imported_globals`

### Changed (LANG71 — TW05-P Part 2: `.tw` module conversions)

- `code/packages/twig/compiler/lexer.tw` — `(typed lenient)` → `(typed strict)`
- `code/packages/twig/compiler/cst-parser.tw` — `(typed lenient)` → `(typed strict)`
- `code/packages/twig/compiler/parser.tw` — `(typed lenient)` → `(typed strict)`
- `code/packages/twig/compiler/emit.tw` — `(typed lenient)` → `(typed strict)`
- `code/packages/twig/compiler/main.tw` — `(typed lenient)` → `(typed strict)`

All 11 compiler modules now run under `(typed strict)`.

---

## [0.8.0] — 2026-05-17

### Added (LANG70 — TW05-P Part 1: Generated Symbol Registration)

- **`TypeEnv::register_record` extended** — in addition to registering the
  record constructor (`TwigKind::Record(name)`), now also registers:
  - `{to_lowercase(name)}?` → `TwigKind::Any`  (record predicate)
  - `{to_lowercase(name)}-{field}` → `TwigKind::Any`  (field accessors, one
    per declared field)

  Example for `(record IirBuilder (name : any) (instrs : any) (reg-count : int) …)`:
  - `iirbuilder?`, `iirbuilder-name`, `iirbuilder-instrs`, `iirbuilder-reg-count`,
    `iirbuilder-label-count`

  These naming conventions match `twig-ir-compiler` exactly (lines 343-348 of
  `compiler.rs`): `prefix = RecordName.to_lowercase()`.

- **`TypeEnv::register_union` extended** — in addition to registering variant
  constructors (`TwigKind::Function { arity }`), now also registers:
  - `{VariantName}?` → `TwigKind::Any`  (variant predicate, **original case**,
    NOT lowercased — mirrors IR compiler line 355)
  - `{to_lowercase(VariantName)}-{field}` → `TwigKind::Any`  (variant field
    accessors, lowercased prefix — mirrors IR compiler lines 357-359)

  Example for `(union Expr (IntLit (value : int) (span : any)) …)`:
  - `IntLit?`, `intlit-value`, `intlit-span`

  The asymmetry between record predicates (lowercased) and union variant
  predicates (original case) is intentional — it mirrors the IR compiler's
  own asymmetry.

### Why `TwigKind::Any` for all generated symbols

- The type checker does not verify accessor return types or enforce field-count
  arity on generated functions; that is done by the IR compiler.
- `Any` suppresses "unresolved variable" errors without introducing false
  arity mismatches for generated accessor calls.

### Tests added (6 — `mod tw05p1_tests`)

| Test | What it verifies |
|------|-----------------|
| `record_predicate_resolves_in_strict` | `(record Point …) (define (f r) (point? r))` → ok |
| `record_accessor_resolves_in_strict` | `(record Point …) (define (f r) (point-x r))` → ok |
| `union_variant_predicate_resolves_in_strict` | `(union Color …) (define (f v) (Red? v))` → ok |
| `union_variant_field_accessor_resolves_in_strict` | `(union Shape (Circle (radius : int))) …` → ok |
| `diagnostic_tw_strict_mode_compiles` | Full `diagnostic.tw` snippet in strict mode → ok |
| `iir_builder_tw_strict_mode_compiles` | Key `iir-builder.tw` functions in strict mode → ok |

All 92 prior tests continue to pass (98 total).

### Compiler modules converted to `(typed strict)`

With generated symbols now registered, 5 additional compiler modules can run
in strict mode:

| Module | Reason safe after LANG70 |
|--------|--------------------------|
| `token.tw` | 0 `define` forms — trivially safe |
| `ast.tw` | 0 `define` forms — trivially safe |
| `iir-types.tw` | 0 `define` forms — trivially safe |
| `diagnostic.tw` | Only calls own constructors (`Diagnostic`, `SevError`, …) |
| `iir-builder.tw` | Calls own accessors (`iirbuilder-name`, …) — safe after this change |

Combined with `span.tw` (LANG69), **6 of 11** compiler modules now use
`(typed strict)`.  The remaining 5 modules (`lexer.tw`, `cst-parser.tw`,
`parser.tw`, `emit.tw`, `main.tw`) call names from imported modules; converting
them requires TW05-P Part 2 (LANG71, multi-module import propagation).

### Backward compatibility

No public API changes.  All registered names are additive; no existing lookups
change.  The `TypeEnv`, `ScopeStack`, `TwigKind`, `type_check`, `check_program`,
and `type_check_source` interfaces are unchanged.

---

## [0.7.0] — 2026-05-17

### Added (LANG69 — TW05-O: Builtin Prelude + span.tw Strict Mode)

- **`TypeEnv::new()` now pre-registers all Twig runtime builtins** as
  `TwigKind::Any` so that calls to builtins no longer produce "unresolved
  variable" warnings in lenient mode or fatal errors in strict mode.

  Registered names include all 43 names from `twig-ir-compiler`'s `BUILTINS`
  const:
  - Arithmetic / comparison: `+`, `-`, `*`, `/`, `=`, `<`, `>`, `<=`, `>=`,
    `modulo`, `remainder`, `quotient`
  - Cons cells: `cons`, `car`, `cdr`
  - Predicates: `null?`, `pair?`, `number?`, `symbol?`, `not`, `boolean?`,
    `equal?`, `list?`
  - List stdlib: `list`, `length`, `append`, `reverse`, `list-ref`, `assoc`
  - Symbol utilities: `symbol-append`
  - Conversions: `number->string`, `string->symbol`, `symbol->string`
  - String / char ops: `string-length`, `string-ref`, `substring`,
    `string-append`, `string->number`, `string=?`, `string<?`, `string>?`,
    `char->integer`, `integer->char`, `char-alphabetic?`, `char-numeric?`,
    `char-whitespace?`
  - I/O: `print`, `host/write_string`, `host/read_line`, `host/read_file`
  - Higher-order: `map`, `filter`, `fold-left`, `fold-right`

  Additionally, **`and` and `or`** are pre-registered.  These two forms are
  special-cased in the IR compiler's `compile_apply` (not in `BUILTINS`),
  but the type checker sees them as plain `Apply` nodes.  Without this
  registration they produced "unresolved variable `and`" errors.

  `TwigKind::Any` is used rather than `Function { arity }` because several
  builtins are variadic (`list`, `string-append`); `Any` suppresses arity
  checks without introducing false positives.  Explicit `(define ...)` stubs
  in test prelude code shadow the pre-registered entries exactly as before.

- **New private method `TypeEnv::register_builtins`** — called from
  `TypeEnv::new()`; isolated so the list is easy to extend without changing
  the constructor signature.

### Tests added (8 — `mod tw05o_tests`)

| Test | What it verifies |
|------|-----------------|
| `builtin_arithmetic_resolves` | `(+ 1 2)`, `(< 1 2)`, `(>= 3 3)` in strict mode → `ok: true` |
| `builtin_list_ops_resolve` | `null?`, `cons`, `car`, `list`, `length` → ok |
| `builtin_string_ops_resolve` | `string-length`, `string-append`, `string=?` → ok |
| `builtin_and_or_resolve` | `(and #t #f)`, `(or #f #t)` → ok |
| `builtin_host_io_resolves` | `(host/read_file "x")` → ok |
| `builtin_hof_resolves` | `(map nil nil)`, `(filter nil nil)` → ok |
| `builtin_does_not_block_stub_shadow` | `(define (+ a b) 0)` shadows pre-registered `+`; call ok |
| `span_tw_strict_mode_compiles` | Full `span.tw` snippet in strict mode → `ok: true`, no errors |

All 84 prior tests continue to pass (92 total).

### No backward-compatibility impact

`TypeEnv`, `ScopeStack`, `TwigKind`, `type_check`, `check_program`, and
`type_check_source` are all unchanged.  Pre-registered builtins are shadowed
by any explicit `define` in user code, just like before.

---

## [0.6.0] — 2026-05-14

### Changed (LANG54 — Generic Refinement Protocol adoption)

- **`src/bridge.rs`** — new module.  Exports `TwigRefinementBridge`, which
  implements `lang_refinement_protocol::RefinementBridge` for Twig's `Expr`
  AST and `TwigKind` type system:
  - `evidence_for` — `IntLit → Concrete`, `VarRef+RefinedInt → Predicated`,
    everything else → `Unconstrained`.
  - `narrowing_facts` — delegates to `narrowing::extract_narrowing_facts`
    (unchanged from LANG53).
  - `narrow_kind` — delegates to `narrowing::merge_kind_with_predicate`
    (unchanged from LANG53).

- **`check.rs` `infer_apply`** — the 40-line manual `Checker::check` loop
  replaced with a single call to `check_call_site_refinements` from
  `lang-refinement-protocol`.  Behaviour is identical; the loop now lives
  in the generic crate and is shared with other languages.

- **`check.rs` `infer_if`** — the 35-line manual narrowing block replaced
  with a call to `compute_if_narrowing` from `lang-refinement-protocol`.
  Scope push/pop and branch inference are unchanged; only the predicate
  extraction + kind-narrowing computation is delegated.

- **`arg_to_evidence` helper removed** — this private function has been
  absorbed into `TwigRefinementBridge::evidence_for`.  No public API change.

- **`Cargo.toml`** — `lang-refinement-checker` dep replaced by
  `lang-refinement-protocol` (which re-exports `Evidence`, `Checker`,
  `CheckOutcome`, etc.).  `lang-refined-types` kept for `TwigKind::RefinedInt`.

### Tests added (10)

10 new tests in `bridge::tests` covering `TwigRefinementBridge` specifically:
`evidence_int_lit_is_concrete`, `evidence_var_ref_with_refined_kind_is_predicated`,
`evidence_var_ref_with_plain_int_is_unconstrained`, `evidence_bool_lit_is_unconstrained`,
`narrow_int_produces_refined_int`, `narrow_refined_int_intersects_predicates`,
`narrow_bool_is_unchanged`, `check_call_site_int_lit_in_range_no_diagnostic`,
`check_call_site_int_lit_out_of_range_is_diagnostic`,
`compute_if_narrowing_narrows_variable`.

All 74 LANG53 tests continue to pass (84 total).

### Backward compatibility

No public API changes.  `type_check`, `type_check_source`, `check_program`,
`TwigKind`, `TypeEnv` are all unchanged.  `TwigRefinementBridge` is new public
API (additive).

---

## [0.5.0] — 2026-05-14

### Added (LANG53 — TW05-C: Refinement Checker Bridge)

- **`TwigKind::RefinedInt(Predicate)`** — new variant carrying a
  `lang_refined_types::Predicate` through the type-checker pass.
  `RefinedInt(p)` is a subtype of `Int`: every value satisfying `p` is a
  valid `Int`, but not every `Int` satisfies `p`.  Mnemonic is `"int"` (same
  as plain `Int`) for stable downstream API compatibility.

- **`type_annotation_to_kind` updated** — `RangeInt { lo, hi }` now produces
  `RefinedInt(Predicate::Range { lo, hi, inclusive_hi: false })` rather than
  the old lossy `Int`.  `MembershipInt { values }` produces
  `RefinedInt(Predicate::Membership { values })`.

- **`annotation_to_refined_type`** — new helper in `kinds.rs`.  Converts a
  `TypeAnnotation` directly to a `lang_refined_types::RefinedType` for storage
  in `TypeEnv::fn_param_refinements`.  Returns `None` for unrefined
  annotations (no proof obligation).

- **`TwigKind::unify` updated** — integer-subtyping rules:
  - `unify(RefinedInt(p), RefinedInt(p))` = `RefinedInt(p)` (same predicate preserved)
  - `unify(RefinedInt(_), RefinedInt(_))` = `Int` (different predicates widen to Int)
  - `unify(RefinedInt(_), Int)` = `Int`  (one refined, one not → Int)
  - `unify(RefinedInt(_), Any)` = `Any`  (Any dominates)

- **`TypeEnv::fn_param_refinements`** — new field
  `HashMap<String, Vec<Option<RefinedType>>>`.  Stores the fully-lowered
  `RefinedType` per parameter for each top-level function that has at least
  one refined annotation.  Only functions with refinement-annotated params are
  stored.

- **`TypeEnv::register_fn_refinements`** — populates `fn_param_refinements`
  during Pass 1.

- **`classify_define` updated** — when the Lambda body has `param_annotations`,
  calls `annotation_to_refined_type` per-param and stores results via
  `register_fn_refinements`.

- **`infer_apply` updated** — call-site refinement checking (TW05-C).
  After arity checking, looks up `fn_param_refinements` for the callee and
  runs `lang_refinement_checker::Checker::check` per annotated argument.
  - `IntLit(n)` → `Evidence::Concrete(n)` → checked exactly.
  - `VarRef → RefinedInt(p)` → `Evidence::Predicated([p])` → checked under `p`.
  - `VarRef → Int / Any` → `Evidence::Unconstrained` → `Unknown`.
  - `ProvenUnsafe(cx)` → `TypeErrorDiagnostic` in all modes.
  - `Unknown` + `Strict` → `TypeErrorDiagnostic`.
  - `Unknown` + `Lenient` → silent.

- **`narrowing.rs`** — new module.  Provides:
  - `extract_narrowing_facts(guard: &Expr) -> Vec<(String, Predicate)>` —
    AST-level guard analysis.  Handles `<`, `<=`, `>`, `>=`, `=` comparisons
    (`VarRef op IntLit` form), `and` conjunction (merges facts with
    `Predicate::and`), and `not` negation (negates facts with `Predicate::not`).
    Conservative: anything else returns an empty Vec.
  - `merge_kind_with_predicate(base: &TwigKind, pred: Predicate) -> TwigKind` —
    narrows a variable's kind by adding a guard predicate.  `Int` → `RefinedInt(p)`;
    `RefinedInt(existing)` → `RefinedInt(and([existing, p]))`; everything else
    unchanged.

- **`infer_if` updated** — flow-sensitive narrowing.  After inferring the
  condition, calls `extract_narrowing_facts` and applies narrowing predicates
  to the true branch (via `push_frame` + `bind`) and negated predicates to the
  false branch.  Uses the existing `ScopeStack` push/pop mechanism with no
  structural changes.

### Tests added (12)

- `refined_kind_from_range_annotation` — `(Int 0 128)` annotation → `RefinedInt`
- `refined_kind_from_membership_annotation` — `(Member int 1 2 5)` → `RefinedInt`
- `unrefined_int_annotation_stays_int` — `int` annotation → plain `Int` (regression)
- `call_site_literal_in_range_no_error` — `(ascii-info 42)` → no error
- `call_site_literal_out_of_range_error` — `(ascii-info 200)` → `TypeErrorDiagnostic`
- `call_site_unconstrained_lenient_silent` — unresolved arg in lenient mode → silent
- `call_site_unconstrained_strict_error` — unresolved arg in strict mode → error
- `narrowing_lt_proves_call` — `(if (< x 128) (ascii-info x) 0)` → no error in then
- `narrowing_and_both_bounds` — `(if (and (>= x 0) (< x 128)) (ascii-info x) 0)` → no error
- `narrowing_not_in_else` — `(if (< x 128) 0 (ascii-info x))` → error in else branch
- `refined_kinds_unify_to_int` — `unify(RefinedInt(p1), RefinedInt(p2)) = Int`
- `no_narrowing_for_non_numeric` — bool/Any guards do not crash narrowing

Plus 13 unit tests added to `narrowing.rs` covering each guard form,
`not`, `and`-merging, and `merge_kind_with_predicate`.

### Dependencies added

- `lang-refined-types = { path = "../lang-refined-types" }`
- `lang-refinement-checker = { path = "../lang-refinement-checker" }`

### Intentional deferrals (planned for TW05-D)

- **Inter-procedural narrowing**: `(if (byte? x) (f x) …)` where `byte?` is a
  user predicate with a declared refinement effect.
- **CFG-based loop invariants**: `FunctionChecker` from `lang-refinement-checker`
  for path-sensitive multi-return-site checking.
- **Return-type annotation checking**: done by `iir-refinement-pass` (LANG42)
  at the IIR level; no duplication here.
- **`let`/`let*` binding refinements**: narrowing inside `let` RHS bindings.

---

## [0.4.0] — 2026-05-14

### Added (LANG51 + LANG52 — string literal and let* type inference)

#### LANG51: `TwigKind::Str` for string literals

- **`infer_expr` `Expr::StrLit` arm** — returns `TwigKind::Str`.  String literals propagate
  their type through the entire inference pass.
- **`profile.rs` `literal_kind`** — `"STRING"` token maps to `Some(KindDecl::Str)`, enabling
  the grammar-type-checker profile to classify string literal tokens as `Str`.

#### LANG52: `let*` sequential binding inference

- **`infer_let_star`** — new helper function; pushes a new scope frame, then for each
  binding: infers the RHS type, binds the name in the current scope (so subsequent
  bindings see it), and infers the body.  Returns the type of the last body expression.
- **`Expr::LetStar` arm** — dispatches to `infer_let_star`.

### Note on version numbering

0.3.0 was the planned standalone LANG51 release; both LANG51 and LANG52 land here as 0.4.0.

---

## [0.2.0] — 2026-05-14

### Added (LANG50 — Generic Grammar Type Checker integration)

- `type_check_source(source) -> Result<TypeCheckResult<AnnotatedNode>, TwigTypeCheckError>`
  — new **compilation-first** entry point.  Runs `parse_to_ast` + `emit_type_declarations`
  + `grammar_type_checker::check` to return a fully-annotated `AnnotatedNode` tree where
  every node carries a `KindDecl` (and thus an IIR `type_hint` via `iir_hint()`).
  Annotation is **always built** — even in `Off` mode — so the IIR compiler can use it
  regardless of enforcement level.
- `TwigLanguageProfile` (`src/profile.rs`) — implements `grammar_type_checker::LanguageProfile`
  for Twig grammar rule names.  Transparent descent through `expr`/`compound`/`form` wrapper
  nodes via `unwrap_expr`.  Handles: literals (`atom` + INTEGER/BOOL_TRUE/BOOL_FALSE/nil,
  `quoted`), var refs (`atom` + NAME), function application (`apply`), lambda binding
  (`lambda_form`), let binding (`let_form`), function-sugar define (`define` with LPAREN sig),
  match expressions (`match_form`), begin sequences (`begin_form`), and if conditionals
  (via `child_exprs` fallback).
- `TwigLanguageProfile` re-exported from `crate` root.
- `AnnotatedNode` re-exported from `crate` root.
- 13 unit tests in `profile.rs` for the new path.

### Dependencies added

- `grammar-type-checker = { path = "../grammar-type-checker" }`
- `type-declarations = { path = "../type-declarations" }`
- `parser = { path = "../parser" }`

### Backward compatibility

- `type_check` and `check_program` are **unchanged** — existing callers work without
  modification.  The new `type_check_source` path is additive only.

---

## [0.1.0] — 2026-05-14

Initial release. TW05-B — base static type checker for Twig.

### Added

- `type_check(source) -> Result<TypeCheckResult<TypedProgram>, TwigTypeCheckError>`
  — parse + check in one call.
- `check_program(program, mode_override) -> TypeCheckResult<TypedProgram>`
  — check an already-parsed `Program`.
- `TwigTypeCheckerImpl` — implements `TypeChecker<Program, TypedProgram>` from
  `type-checker-protocol`.
- `TypedProgram { program, env }` — original AST plus populated `TypeEnv`.
- `TwigTypeCheckError` (`#[non_exhaustive]`) — `Parse(TwigParseError)` only;
  type errors live in `TypeCheckResult::errors`.
- `TwigKind` enum (`#[non_exhaustive]`): `Int`, `Bool`, `Nil`, `Symbol`,
  `Str`, `List`, `Record(String)`, `Union(String)`, `Function { arity }`, `Any`.
- `TwigKind::mnemonic() -> &'static str` — stable lowercase display string.
- `TwigKind::unify(a, b) -> TwigKind` — return shared kind or widen to `Any`.
- `TypeEnv` — global declaration table with `globals`, `aliases`, `records`,
  `unions` maps.
- `ScopeStack` — push/pop/bind/lookup for lexical scope.

### Behaviour

**Two-pass algorithm:**

1. **Pass 1 (declaration collection)**: walk all `Form`s, populate `TypeEnv`
   with records, unions, type aliases, and top-level define kinds before any
   body is walked.  Forward references and mutual recursion work correctly.

2. **Pass 2 (expression walking)**: infer `TwigKind` for every `Expr`,
   accumulate `TypeErrorDiagnostic`s.  Checks performed:
   - **Unresolved variables**: `VarRef` not in scope → diagnostic.
   - **Call arity**: `Apply` where callee resolves to `Function { arity }` →
     `check_arity` compares expected vs actual.
   - **Match exhaustiveness**: `Match` with a `Union` scrutinee →
     `check_exhaustiveness` checks every variant is covered (or wildcard present).

**Typed mode enforcement:**

- `Off` (no module or `(typed off)`) → checker skipped entirely; `ok: true`.
- `Lenient` → errors collected; `ok: true` regardless.
- `Strict` → errors collected; `ok: errors.is_empty()`.

### Notes

- Pure data → typed AST + diagnostics.  Two deps (`twig-parser`,
  `type-checker-protocol`), both capability-empty.  No I/O, no FFI, no unsafe.
- 34 unit tests (28 explicit + 3 doc tests + 3 module-level) covering each atom
  kind, variable resolution, define classification, arity checking (correct/
  too-few/too-many/zero-arity), type aliases (registered + opaque resolution),
  record and union registration, match exhaustiveness (wildcard/binding/all-
  variants/non-exhaustive), lambda and let scoping, begin last-kind, all three
  typed modes, `check_program` direct path, and parse error path.
- Filed as follow-ups in README: TW05-C (refinement solver for `RangeInt` /
  `MembershipInt`), field type threading in match patterns, dependent-type
  resolution, cross-module import checking.
