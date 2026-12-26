## [0.6.26] — 2026-09-01 (W35 third slice — `func_identities`, `LocalFunctionRef`, `GlobalStorage`, `instance_identity`)

Slice 3 of 4 for `code/specs/W35-wasm-cross-instance-function-identity.md`.
Adds the "wasm-runtime instantiation/import-wiring" machinery the spec's
own design calls for — `WasmInstance::func_identities` (mirrors
`tag_identities`'s own construction loop exactly), `LocalFunctionRef` (the
"wrap MY OWN local function, called by raw index" counterpart to
`wasm-conformance::CrossModuleFunction`), `WasmRuntime::call_by_index`,
`GlobalStorage`-based globals, and a real `SelfFunctionResolver`
implementation (`InstanceSelfResolver`) — but with ONE MAJOR,
evidence-backed deviation from the spec's own literal design, described
in detail below, because the spec's own recommended construction-order
resolution is structurally unsound for the common case it was built to
handle.

### MAJOR deviation: `instantiate()` does NOT do the spec's own two-phase `Rc::try_unwrap` construction

The spec's own design (§6/"Recommended slice decomposition," item 3)
calls for: build `WasmInstance` with elem/global resolution deferred,
`Rc::new(RefCell::new(instance))` it, run an elem/global "fixup" pass that
resolves each entry into a real `FuncRefTarget` via a `LocalFunctionRef`
closing over that SAME `Rc`, then `Rc::try_unwrap` back to the plain
`WasmInstance` `instantiate()`'s own signature promises — claiming this
unwrap "MUST be infallible... nothing else holds a reference yet."

**This claim is false, and not merely for an edge case.** A
`LocalFunctionRef` resolved for an elem-segment entry (or a funcref-typed
global initializer) referencing the SAME module's OWN local function —
`linking.wast`'s own `$Mt`/`$g` example, this spec's own motivating case,
is exactly this shape — necessarily holds `instance:
instance_rc.clone()`, and that clone gets written into `instance`'s OWN
`tables`/`globals`, which are THEMSELVES part of the SAME `instance` the
`Rc` wraps. This is an unavoidable SELF-referential `Rc` cycle (not the
two-INSTANCE cycle the spec's own "Security and lifetime consideration"
section already anticipated and accepted for a bounded-lifetime registry)
— `instance_rc`'s strong count becomes `1 + (however many local functions
got referenced by this module's own elem/global entries)`, never `1`
again, so `Rc::try_unwrap` fails UNCONDITIONALLY the moment even ONE such
entry exists — which is the common, expected case for real WASM modules,
not a rare one.

**Reproduced directly, not theorized**: implementing the spec's own
literal design made this crate's own pre-existing
`table_init_copy_elem_drop.rs::active_element_segment_on_an_is64_table_
applies_at_instantiation_time` test (`(elem (table $t0) (i64.const 1)
func $one $two)` — two of the module's OWN local functions, written by
the module's OWN active elem segment) panic on `Rc::try_unwrap`, on every
single run, with exactly the message the spec's own verification-plan
note anticipated for "a bug that leaks an extra `Rc` clone" — except this
isn't a leak-able bug, it's a structural certainty for this shape.

**Root cause**: `instantiate()`'s own signature promises to return a
bare, OWNED `WasmInstance` — it does not, and structurally CANNOT, own
that instance's long-term lifetime. A `LocalFunctionRef`'s
`Rc<RefCell<WasmInstance>>` is only ever sound to construct when
SOMETHING holds a genuinely long-lived, PERMANENT `Rc` for the instance's
whole real lifetime — exactly what `wasm-conformance`'s `ModuleRegistry`
already does (`Rc<RefCell<HashMap<..., Rc<RefCell<WasmInstance>>>>>`,
held for an entire script's lifetime, cycle-tolerant BY DESIGN per the
spec's own security section: "a cycle within one registry is harmless
there, since the WHOLE registry, cycle and all, is freed together").
`instantiate()` itself has no such permanent home to offer. A
`Weak`-based redesign doesn't rescue this either: `Rc::try_unwrap`'s own
`into_inner()` frees the allocation a `Weak` would need to `upgrade()`
from, forever, the moment `instantiate()` returns — there would be
nothing left to upgrade to, ever again, even after a caller re-wraps the
RETURNED `WasmInstance` in its own, unrelated, brand-new `Rc`.

**Resolution actually shipped**: `instantiate()` does NOT attempt real
cross-instance funcref resolution for its own elem-segment/global-
initializer entries — they stay exactly as slice 2 left them
(`TableElement::Raw`/an unresolved raw index in `GlobalStorage::value`),
resolved LAZILY, on read, against whichever ctx actually dispatches them
— which is EXACTLY CORRECT for the single-instance case (the only case
this slice's own corpus baseline is expected to move for) and a KNOWN,
PRE-EXISTING, still-open gap for the genuinely cross-instance case
(unchanged by this slice, exactly as it was before it — that gap is
slice 4's job, via `wasm-conformance`'s own `ModuleRegistry`, which CAN
safely sustain the resulting cycle). `LocalFunctionRef`/
`resolve_func_ref_for_instance`/`InstanceSelfResolver`/`WasmRuntime::
call_by_index` remain fully implemented, `pub`, and directly unit-tested
— genuinely additive, tested infrastructure, ready for slice 4 to invoke
SAFELY from `ModuleRegistry`'s own permanent `Rc`.

### Further deviation: `build_engine` does not install a `SelfFunctionResolver` either

For the identical structural reason: `build_engine(&self, instance: &mut
WasmInstance)` only ever has a plain `&mut WasmInstance`, never a live
`Rc<RefCell<WasmInstance>>`, for ordinary per-call execution (`call`/
`call_typed`). Making one available would require either (a) breaking
`call`/`call_typed`'s own public signature to require callers to already
hold the instance behind an `Rc<RefCell<..>>` (an out-of-scope, much
larger API change — this slice's own scope is explicit that `call`/
`call_typed` stay unchanged), or (b) new cross-module wiring in
`wasm-conformance`'s `Executor`/`ModuleRegistry` to re-establish a
self-reference on every `Rc`-wrap it performs (explicitly slice 4's job).
`build_engine` DOES call the new `set_func_identities`/
`set_instance_identity` unconditionally — both are plain `u64`/`Vec<u64>`
values, no `Rc` involved, no structural issue.

### New types / fields

- **`WasmInstance::func_identities: Vec<u64>`** (new) — mirrors
  `tag_identities`'s own construction loop in `instantiate()` EXACTLY,
  sharing the SAME `NEXT_TAG_IDENTITY` counter (the spec's own explicit
  "tags and functions are never compared against each other, so sharing
  one counter is harmless" reasoning): an imported function adopts
  `host_func.identity()` verbatim; a module-defined function mints a
  fresh identity.
- **`WasmInstance::instance_identity: u64`** (new, further deviation from
  the spec's own literal text — not named anywhere in its design) —
  minted once per `instantiate()` call from a NEW, dedicated
  `NEXT_INSTANCE_IDENTITY` counter (kept separate from
  `NEXT_TAG_IDENTITY`, unlike `func_identities` — there's no "spec
  explicitly calls for sharing" reasoning for an instance identity).
  Exists purely to support `wasm-execution`'s new
  `FuncRefTarget::owner_instance_identity`/`effective_local_index`
  mechanism — see that crate's own CHANGELOG for the concrete recursion-
  depth regression it avoids.
- **`LocalFunctionRef`** (new, private struct, `HostFunction` impl) —
  wraps one of an instance's own functions (exported or not) for by-index
  dispatch, mirroring `wasm-conformance::CrossModuleFunction`'s own
  snapshot-at-construction pattern (`func_type`/`identity`/`group_shape`/
  `is_final`/`canonical_type`, all snapshotted from the owning instance at
  resolution time). `call` dispatches via the new `WasmRuntime::
  call_by_index`, not `call_typed` (works for non-exported functions too).
- **`resolve_func_ref_for_instance`** (new, `pub fn`) — the shared
  resolution logic `InstanceSelfResolver` delegates to; mirrors
  `wasm_execution::WasmExecutionContext::resolve_function_ref`'s own
  import/local split, usable before any `WasmExecutionContext` exists.
  `pub` (not merely `pub(crate)`) so a future slice-4 embedder can call it
  directly against its OWN permanent `Rc`.
- **`InstanceSelfResolver`** (new, `pub struct { pub instance:
  Rc<RefCell<WasmInstance>> }`, implements `wasm_execution::
  SelfFunctionResolver`) — `pub` for the identical forward-looking reason.
- **`WasmRuntime::call_by_index`** (new, `pub fn`) — exposes the
  already-existing private `call_engine` under a by-index (not
  by-export-name) contract. Purely additive: `call`/`call_typed`
  unchanged, both still delegate to the same `call_engine` internally.
- **`WasmInstance::globals: Vec<Rc<RefCell<GlobalStorage>>>`** (was
  `Vec<Rc<RefCell<WasmValue>>>`) — see `wasm-execution`'s own CHANGELOG
  (`GlobalStorage`, design §7) for the full rationale. `instantiate()`'s
  own global-construction loop wraps each computed value as `GlobalStorage
  { value, func_ref: None }` — a funcref-typed global's `ref.func`-
  produced initial value stays UNRESOLVED here too (same reasoning as
  elem segments above: no `Rc<RefCell<WasmInstance>>` exists yet at this
  point in construction, and even if it did, eagerly resolving it would
  hit the identical self-referential-cycle problem this slice's own
  headline deviation documents).

### Downstream ripple (mechanical)

- Every `HostInterface` impl in this crate's own module (`WasiStub`,
  `WasiEnv`) and test module (`TestHost`, `GroupShapeHost`,
  `CanonicalHost`, `TagTestHost`, `LinkingTestHost`, plus
  `tests/shared_memory_table_import.rs`, `tests/elem_before_data_
  ordering.rs`, `tests/shared_global_import.rs`'s own test-only hosts) —
  `resolve_global`'s return type follows `wasm-execution`'s
  `GlobalStorage` change.
- `tests/call_typed_with_v128.rs`'s own hand-built `WasmInstance` literal
  gains `func_identities`/`instance_identity` fields.
- `wasm-conformance::RegistryHost::resolve_global` and its own global-read
  `Action::Get` handler — see that crate's own CHANGELOG.
- `lang-aot`'s own test-only `HostInterface` doubles (`tests/lang_matrix.
  rs`, `tests/wasm_emit.rs`) needed the identical mechanical fix.

### New tests (verification plan)

- `instantiate_builds_func_identities_mirroring_tag_identities_imported_
  adopts_verbatim_module_defined_mints_fresh` — verification plan (a).
- `instantiate_mints_a_fresh_instance_identity_per_call_never_reused` —
  the `instance_identity` counterpart to the pre-existing tag-identity
  test of the same shape.
- `local_function_ref_dispatches_to_the_right_function_body_via_a_raw_
  index_unrelated_to_any_export` — verification plan (b): a genuinely
  UNEXPORTED function, resolved and dispatched purely by raw index.
- `resolve_func_ref_for_instance_of_an_imported_function_reuses_its_
  existing_identity_and_is_owner_agnostic` — the import-branch
  counterpart.
- `instance_self_resolver_installed_on_a_hand_built_engine_dispatches_a_
  local_function_via_ref_func_and_call_ref` — proves `InstanceSelfResolver`/
  `set_self_resolver` work end-to-end over a long-lived, test-owned `Rc`
  (never unwrapped — the self-cycle problem this slice's own headline
  deviation documents doesn't apply to a caller who never needs to
  recover a plain, owned value back out).
- `instantiate_never_panics_on_a_module_whose_own_active_elem_segment_
  references_its_own_local_functions` — verification plan (c), reworked:
  the ORIGINAL ask ("prove the two-phase `Rc::try_unwrap` construction
  never panics") no longer applies verbatim since that construction was
  removed; this test instead pins the CONCRETE regression that removal
  fixes — a real module in exactly the shape that broke the spec's own
  literal design instantiates cleanly and dispatches correctly.

### Verification

- `cargo build --workspace`: clean (see `wasm-execution`'s own CHANGELOG
  for the full downstream-consumer sweep).
- `cargo test -p wasm-runtime`: 66 lib tests (60 pre-existing + 6 new) +
  33 integration tests across 9 files, all passing. Verified via `git
  stash` A/B: every pre-existing test still passes unchanged.
- `cargo run --release --bin wasm_conformance_report -p wasm-conformance
  -- --write-baseline`: regenerated baseline byte-for-byte identical to
  the pre-slice-3 committed one — no corpus regression, and (per this
  slice's own scope: the real cross-instance fix is deferred to slice 4)
  no corpus improvement either, exactly as expected.
- `cargo clippy -p wasm-execution -p wasm-runtime -p wasm-validator -p
  wasm-conformance --all-targets -- -D warnings`: clean (required making
  `LocalFunctionRef`'s two supporting items `pub` — see above — since a
  private item genuinely unused by any non-test code trips `dead_code`
  under `-D warnings` without `--all-targets`, and this slice's own
  production code deliberately never constructs one).

