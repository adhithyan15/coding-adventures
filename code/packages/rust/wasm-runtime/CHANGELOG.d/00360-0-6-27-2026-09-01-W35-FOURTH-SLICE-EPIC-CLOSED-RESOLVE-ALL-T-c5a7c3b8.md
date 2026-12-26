## [0.6.27] — 2026-09-01 (W35 fourth slice, epic closed — `resolve_all_table_funcrefs`, `owner_instance_identity` fix, ephemeral-instance trap-path fixup)

Slice 4 of 4 for `code/specs/W35-wasm-cross-instance-function-identity.md`
— the epic's closing slice. Per this slice's own real-code audit (the
spec's own decomposition assumed this slice would be "mostly
verification, not new machinery" — that undersold it, similar to how
slice 3 found its own major deviation): the real remaining work spanned
`wasm-conformance`'s registry-driven fixup (see that crate's own
CHANGELOG), a genuine correctness bug in slice 3's own `owner_instance_
identity` tagging for imports (see `wasm-execution`'s own CHANGELOG), AND
a previously-unaddressed case neither slice 3 nor the spec's own
decomposition named: a module whose OWN active elem segment writes into a
SHARED table before a LATER trap (a data segment, or its own start
function) discards the `WasmInstance` `instantiate()` would otherwise
return.

### New: `resolve_all_table_funcrefs` (`pub`) — the shared table-fixup logic

Resolves every `TableElement::Raw` entry in every table an instance
exposes (owned OR imported — see its own doc comment for why "owned only"
misses `linking.wast`'s own motivating case) into a real, cross-instance-
safe `TableElement::Func`, via `resolve_func_ref_for_instance`. Skips any
table not declared FUNCREF-family (`combined_table_element_type`, new,
checks `wasm_types::TableType::element_type`) — a REAL, reproduced
regression this slice found and fixed before finalizing: an earlier
version resolved EVERY `Raw` entry unconditionally, corrupting `elem.
wast`'s own "Initializing a table with an externref-type element segment"
test (a real `(ref.extern 42)` payload, stored as `Raw(42)` for a
completely unrelated reason, got reinterpreted as function index `42`).

`pub` so both `wasm-conformance`'s `ModuleRegistry`-driven post-
registration fixup AND this crate's own `instantiate()` (see below) share
identical logic rather than maintaining two copies that could drift.
Deliberately does NOT also resolve funcref-typed globals — see
`wasm-conformance`'s own CHANGELOG for the full, reproduced regression
(`return_call_ref.wast`'s own deep tail-recursion tests exhausting `wasm-
execution`'s `func_ref_heap`) that scope was backed out of.

### New: `instantiate()`'s own error-path fixup, for the "ephemeral trap-discarded instance" case

**Not anticipated by the spec's own slice decomposition, or by slice 3's
own extensive analysis of the construction-order problem — found during
this slice's own corpus verification.** `linking0.wast`/`linking3.wast`
(and 3 of `linking.wast`'s own remaining failures) share a shape neither
the spec nor slice 3 named: an ANONYMOUS module (typically `assert_trap`-
wrapped, so it's instantiated via `grade_assert_unlinkable`'s throwaway
call, never registered anywhere) imports a SHARED table, writes into it
via its OWN active elem segment (which succeeds), and only THEN traps —
either on a later data segment, or on its own `(start ...)` function
calling `unreachable`. `instantiate()` returns `Err`, discarding the
`WasmInstance` value entirely — so THERE IS NO `Rc<RefCell<WasmInstance>>`
for `wasm-conformance`'s own post-registration fixup to ever run against;
the module never reaches registration at all.

**Resolution**: on EITHER trap path (the combined elem/data-segment loop,
now wrapped in an IIFE returning `Result<(), TrapError>` with its own
bodies byte-for-byte UNCHANGED; or a trapping start-function call), before
propagating the error, build a TEMPORARY `Rc<RefCell<WasmInstance>>` from
this call's own live state (cloned `Table`/`LinearMemory`/etc. handles —
cheap, shares the same underlying storage per W28) and run
`resolve_all_table_funcrefs` against it, best-effort, THEN return the
original `Err`. This does NOT reintroduce slice 3's own self-referential-
cycle problem: unlike the SUCCESS path (which must `Rc::try_unwrap` back
to a bare `WasmInstance`, and would fail unconditionally the moment any
`LocalFunctionRef` clones the `Rc`), the ERROR path never needs `try_
unwrap` to succeed — it's returning `Err`, not a bare owned value. Any
`FuncRefTarget` this resolves and durably writes into a SHARED table holds
its OWN `Rc` clone of the temporary instance, keeping it alive via
ordinary refcounting long after this `instantiate()` call returns and its
own local `temp_rc` binding is dropped — the identical "an `Rc` survives
via whoever still holds a clone" reasoning `wasm-conformance`'s own
`ModuleRegistry` already relies on for the success path.

This closes `linking0.wast` (0/1 → 1/1) and `linking3.wast` (5/6 → 6/6)
completely, and 3 of `linking.wast`'s own remaining 6 failures (the
identical shape, embedded inline in that file's own later sections).

### `resolve_func_ref_for_instance`: `owner_instance_identity` fix for imports

See `wasm-execution`'s own CHANGELOG for the full rationale (a real,
corpus-verification-found bug, not a smaller detail): the import branch
now tags `owner_instance_identity: Some(instance.instance_identity)`, not
`None` as slice 3 had it. Fixed alongside the mirroring change in
`wasm-execution::WasmExecutionContext::resolve_function_ref`'s own import
branch.

### `wasm-conformance` wiring this slice deliberately does NOT add

Per a careful re-entrancy analysis (this slice's own security-review
pass): installing a real `SelfFunctionResolver` (`InstanceSelfResolver`)
on `wasm-conformance`'s OWN per-call execution (i.e. wiring `set_self_
resolver` into the `WasmExecutionEngine` behind `WasmRuntime::call_typed`/
`call_typed_with_v128` for a REGISTERED, `Rc`-wrapped instance) is
UNSOUND, not merely unnecessary: it would require holding `instance_rc.
borrow_mut()` for the call's whole duration while ALSO giving the
resolver a clone of that SAME `Rc` — the first live `ref.func`/`table.
init` of a LOCAL function during that SAME call (a routine, well-tested
pattern, e.g. `tests/wasm32_call_ref.rs`'s own pre-existing tests) would
call `resolve_func_ref_for_instance`, which does `instance_rc.borrow()`
on the ALREADY-mutably-borrowed `RefCell` — a guaranteed, immediate panic
on every such call through a registered instance, not a rare edge case.
`build_engine`'s own existing choice to never install a resolver for
ordinary per-call execution (slice 3's own documented reason: no `Rc`
available) turns out to be doubly correct — even WERE an `Rc` available
via new wiring, using it this way is unsound. This is a documented,
deliberate non-implementation of one detail the task description that
kicked off this slice suggested, backed by concrete `RefCell`-borrow
semantics, not an oversight — see the spec's own closing addendum for the
full writeup.

### Security review: two real findings, both fixed

A dedicated security-review pass on this slice's own diff (focused on
re-entrancy/borrow-panic risk, cycle-driven resource exhaustion, and
`owner_instance_identity` correctness — the three areas this slice's own
mechanism touches most directly) found two real, actionable issues:

1. **HIGH — a NEW, deterministic `RefCell` re-entrant-borrow panic**, on
   an entirely ORDINARY (non-circular) linking pattern: instance `B`
   calls into instance `A` (an ordinary cross-module `call`, holding `B`'s
   own `Rc<RefCell<WasmInstance>>` borrowed for the call's whole
   duration); `A`'s own `call_indirect` then dispatches a table entry `B`
   itself earlier wrote (a `LocalFunctionRef` targeting `B`); `A`'s own
   `effective_local_index` identity scan can't find `B`'s function in
   `A`'s own `func_identities` (never imported by `A`), so dispatch falls
   through to `target.callable.call(..)`, re-entering `B`'s OWN,
   ALREADY-borrowed instance. This is distinct from `CrossModuleFunction`'s
   own already-documented, accepted "genuinely mutual cross-instance
   cycle" risk — `B` calls `A` exactly once; `A` never imports anything
   from `B`, it merely dispatches a stored reference. Before this slice,
   `LocalFunctionRef` was never reachable from production code at all, so
   this path never ran; this slice's own fixup pass made it reachable.
   **Fix**: `LocalFunctionRef::call` (this crate) and
   `CrossModuleFunction::call` (`wasm-conformance`) now use
   `try_borrow_mut` instead of a bare `borrow_mut()`, converting the
   conflict into a clean `TrapError` instead of a process-aborting panic.
2. **MEDIUM — silent misattribution of a foreign instance's raw table
   write**: the FIRST version of `resolve_all_table_funcrefs` scanned
   every currently-`Raw` entry in every table an instance could see, on
   the theory that "the only `Raw` entries left by the time this
   instance's own fixup runs are ones it just wrote." That theory is
   false: a LIVE `table.init`/`table.set`/`table.fill`/`table.grow` on
   some OTHER, ALREADY-registered instance sharing the same table can
   leave a `Raw` entry there too, at any later point — a scan-based fixup
   for a THIRD instance merely importing that table (writing nothing of
   its own) could not tell such a foreign, stale entry apart from one it
   should resolve in ITS OWN context, silently misattributing it. **Fix**:
   `WasmInstance` gains a new field, `active_elem_writes: Vec<(u32, u32,
   u32)>` (`(table_index, offset, count)`), populated ONLY at the exact
   moment `instantiate()`'s own active-elem-segment loop successfully
   writes into a table. `resolve_all_table_funcrefs` now resolves ONLY
   the slots this list names, never scanning for `Raw` entries at all —
   structurally eliminating the misattribution.

Both findings backed by concrete, reproduced repro scripts (now permanent
regression tests in `wasm-conformance`'s own test suite — see that
crate's own CHANGELOG). The LOW finding (this slice's own fixup pass
makes an `Rc` self-reference cycle through a resolved local funcref the
COMMON case for any module with a funcref table + elem segment, not the
rare case the spec's own "Security and lifetime consideration" section
originally described) is a real, worth-noting refinement of that
section's own risk characterization, not a new class of risk — the
section's own conclusion (bounded by "this harness's whole registry is
freed together," no structural fix required) still holds; see the spec's
own closing addendum for the updated note.

### Verification

- `cargo build --workspace`: clean (`lang-aot` and every other downstream
  consumer explicitly checked).
- `cargo test -p wasm-runtime`: 67 lib tests (66 pre-existing, one renamed
  and its assertion corrected to match the `owner_instance_identity` fix
  — see `wasm-execution`'s own CHANGELOG) + 33 integration tests across 9
  files, all passing. Verified via `git stash` A/B: identical test COUNTS
  before/after across `wasm-execution`/`wasm-runtime`/`wasm-validator`/
  `wasm-conformance` together, all green both times.
- `cargo run --release --bin wasm_conformance_report -p wasm-conformance
  -- --write-baseline`, diffed programmatically against the pre-slice-4
  baseline across all 257 files — see `wasm-conformance`'s own CHANGELOG
  for the complete per-file accounting. `elem.wast`/`linking.wast`/
  `linking0.wast`/`linking3.wast` move as expected; `linking0.wast`/
  `linking3.wast` reach FULL pass; `linking.wast` reaches FULL pass
  (65/65); `elem.wast` reaches 18/19 (one remaining failure confirmed,
  via the SAME `git stash` A/B methodology, to be a PRE-EXISTING,
  W35-unrelated externref bug — see `wasm-conformance`'s own CHANGELOG).
  Zero other file's tally moved.
- `cargo clippy -p wasm-execution -p wasm-runtime -p wasm-validator -p
  wasm-conformance --all-targets -- -D warnings`: clean.

