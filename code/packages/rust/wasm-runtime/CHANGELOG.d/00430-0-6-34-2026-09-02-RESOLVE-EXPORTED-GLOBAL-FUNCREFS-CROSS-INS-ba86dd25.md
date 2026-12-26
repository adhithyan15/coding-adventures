## [0.6.34] — 2026-09-02 — `resolve_exported_global_funcrefs`: cross-instance funcref-GLOBAL propagation (W35 fifth slice)

Closes the residual gap this crate's own 0.6.33 entry (immediately below)
named explicitly and left deliberately out of scope: `elem.wast`'s
"Initializing a table with imported funcref global" case, the LAST
remaining real (non-`NotYetSupported`) failure anywhere in the pinned
257-file WebAssembly spec testsuite. Confirmed live before this fix
(`(module $module4 (func $const-i32 (result i32) (i32.const 42)) (global
(export "f") funcref (ref.func $const-i32))) (register "module4"
$module4) (module (import "module4" "f" (global funcref)) ... (elem
(offset (i32.const 0)) funcref (global.get 0)) (func (export
"call_imported_elem") ... (call_indirect ... (i32.const 0))))
(assert_return (invoke "call_imported_elem") (i32.const 42))`): traps
with "call stack exhausted" instead of returning 42 -- `call_imported_
elem`'s own `call_indirect` was silently misdispatching to ITSELF
(unbounded self-recursion), not `$module4`'s real function, the exact
"silent wrong dispatch" hazard class W35 exists to close for tables.

**Root cause, traced precisely**: `$module4`'s exported global's `ref.
func`-produced value is deliberately left unresolved by `instantiate()`
itself (`func_ref: None`, a raw local index in `value` -- see the globals-
construction loop's own doc comment; W35 third slice already explains why
`instantiate()` itself cannot safely mint a `LocalFunctionRef` for its own
export, the self-referential `Rc` cycle problem). The importing module's
own active elem segment applies `(global.get 0)` against the SHARED
`GlobalStorage` cell -- but `element_values`'s own computation (0.6.33)
flattens every global to a bare `WasmValue` snapshot (`global_values`,
fed to `evaluate_const_expr_gc`), discarding `GlobalStorage::func_ref`
entirely. The resulting raw index (`$module4`'s own local index 0) gets
written into the importer's table as an unresolved `TableElement::Raw`,
and `resolve_all_table_funcrefs`'s own post-registration fixup pass
(W35 fourth slice) resolves a `Raw` entry against the RESOLVING
instance's own combined function-index space -- correct for a `ref.func`
literal written by that SAME instance, but wrong here: `0` names
`$module4`'s own function, not the importer's local index 0
(`call_imported_elem` itself, which is exactly why the corpus case
recurses into itself). `resolve_all_table_funcrefs`'s own doc comment
already named this as a deliberately out-of-scope gap ("Why NOT globals
too... no vendored corpus file needs cross-instance funcref-GLOBAL
resolution at all") -- true when written, no longer true once 0.6.33's
parser generalization let this exact construct parse and reach the
executor for the first time.

**Fix, two small, targeted pieces, matching this campaign's "minimal fix,
reuse the existing W35 machinery" discipline -- no `WasmValue`/
`evaluate_const_expr_gc` signature change, no broadening of `resolve_all_
table_funcrefs`'s own scope**:

1. New `pub fn resolve_exported_global_funcrefs(instance_rc:
   &Rc<RefCell<WasmInstance>>) -> Result<(), TrapError>`, the missing twin
   of `resolve_all_table_funcrefs` for globals -- called from the exact
   same post-`instantiate()`, post-`Rc`-wrap, pre-registry-insertion point
   in `wasm-conformance` (see that crate's own CHANGELOG). Deliberately
   scoped to EXPORTED funcref-typed globals only, never every module-
   defined one: `resolve_all_table_funcrefs`'s own "Why NOT globals too"
   doc comment already documents the concrete, previously reproduced
   regression a broader attempt caused (`return_call_ref.wast`'s own
   unexported `$count`/`$even`/`$odd` deep-tail-recursion helpers --
   confirmed by direct read of that file -- would have every `global.get`
   mint a fresh `func_ref_heap` handle per read, unbounded across
   thousands of tail-call-optimized "logical" recursive steps that never
   reset the heap). Narrowing to "exported only" fixes the cross-instance
   case (only an EXPORTED global can ever be `import`ed by a different
   instance in the first place) while structurally avoiding that
   regression (an unexported global is never touched, full stop). Also
   guards against double-resolving a RE-EXPORTED (imported-then-exported)
   global: `func_ref.is_some()` is checked first, since the shared cell
   may already have been resolved by the ORIGINAL exporting instance's
   own earlier pass.
2. `instantiate()`'s own elem-item-expr evaluation loop (0.6.33's
   `element_values`) now ALSO builds a parallel `element_func_refs:
   Vec<Vec<Option<FuncRefTarget>>>`, populated via a new, narrowly-scoped
   `global_get_index(expr)` helper: if an item's expr is syntactically
   EXACTLY `global.get <idx>` (the one shape that can carry a genuinely
   cross-instance funcref through this loop -- a funcref-typed constant
   expression is always exactly one instruction, per the real spec's own
   restriction, so this single-instruction check is exhaustive, not a
   heuristic) and `globals[idx]`'s own `func_ref` is `Some` (populated by
   (1) above, for an already-registered exporting instance, by the time
   THIS module's own `instantiate()` runs), the active-elem-write loop
   writes `TableElement::Func(target)` directly instead of `TableElement
   ::Raw` -- correctly resolved from the moment it's written, never
   touched by `resolve_all_table_funcrefs`'s own later fixup at all (it
   only ever acts on a `Raw` entry).

**Verification**: `cargo run --release --bin wasm_conformance_report -p
wasm-conformance -- --write-baseline`, diffed programmatically
(`tests/fixtures/testsuite-status.json`'s `files` dict) against the
pre-fix baseline across all 257 files: `elem.wast`'s `assert_return`
tally is the ONLY change anywhere in the corpus, `{pass: 26, fail: 1}` ->
`{pass: 27, fail: 0}` -- confirming a corpus-wide ZERO real `Fail`
directives remain, the first time this has been true for the entire
257-file testsuite. Two new unit tests directly exercise `resolve_
exported_global_funcrefs` (the positive "exported global resolves to the
declaring function's real identity" case, and the negative "an
UNEXPORTED funcref global is never eagerly resolved" regression guard for
the `return_call_ref.wast` class of hazard); `wasm-conformance` gains a
hand-built, minimal end-to-end reproduction of this exact corpus case
(see that crate's own CHANGELOG). `cargo test -p wasm-runtime`: 77 (lib,
+2) + 43 (integration suites) passed, 0 failed -- confirmed via a
`git stash` A/B against the pre-fix tree (75 lib tests passed before, all
still passing after, plus the 2 new ones). `cargo clippy --release
--all-targets`: clean.

