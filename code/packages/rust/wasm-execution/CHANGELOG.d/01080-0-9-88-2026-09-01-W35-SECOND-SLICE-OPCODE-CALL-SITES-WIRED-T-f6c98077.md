## [0.9.88] - 2026-09-01 (W35 second slice — opcode call sites wired to `FuncRefTarget`/`func_ref_heap`)

Slice 2 of 4 for `code/specs/W35-wasm-cross-instance-function-identity.md`:
`ref.func`/`table.get`/`table.set`/`call_indirect`/`return_call_indirect`/
`call_ref`/`return_call_ref`/`table.fill`/`table.init`/`table.copy`/
`table.grow` now go through the `FuncRefTarget`/`func_ref_heap`/
`TableElement` machinery slice 1 landed as pure representation.
`self_resolver` is unset by every test in this crate (nothing implements
`SelfFunctionResolver` yet — that's slice 3), so this slice is still
single-instance-only: it makes the SAME-instance case route through the
new mechanism transparently, with byte-for-byte unchanged behavior (test
counts, corpus baseline) — it does not yet fix any cross-instance corpus
case (`elem.wast`/`linking*.wast`, slice 3/4's job).

**Three deliberate deviations from the spec's own literal pseudocode**,
each forced by a concrete, reproduced regression this crate's own test
suite or the pinned corpus already exercised — not discretionary choices:

1. **`FuncRefTarget::local_index: Option<u32>`** (new field, not in the
   spec's §4 code block). The spec's literal `resolve_function_ref` errors
   for any LOCAL (non-imported) function with no `self_resolver`
   installed, claiming "nothing in `wasm-execution`'s own test suite
   constructs that case." False: `tests/wasm32_call_ref.rs`'s
   `call_ref_calls_the_referenced_function`/`return_call_ref_tail_calls_
   through_a_reference` both `ref.func` a purely local function and
   dispatch it via `call_ref`, with no resolver ever installed, and both
   passed before this slice. `local_index` (`Some(idx)` for both an
   import and a self-resolver-less local fallback, `None` only for a
   future genuinely cross-instance target) lets every real dispatch site
   keep using the pre-existing `call_function`/`pending_tail_call`
   mechanism — a fully transparent refactor for everything reachable in
   this slice. `resolve_function_ref` itself stays byte-for-byte faithful
   to the spec (verified directly by this slice's own new unit test (b),
   which calls it — not the lenient `resolve_function_ref_for_dispatch`
   wrapper real opcodes use — directly).
2. **`TableElement` enum** (`Raw(u32) | Func(FuncRefTarget)`), not the
   spec's bluntly `Option<FuncRefTarget>`. `Table`/`TableStorage` are NOT
   funcref-specific at the storage layer in this codebase (confirmed: it
   tracks no declared element type at runtime, and the real corpus vendors
   genuine EXTERNREF tables through this exact same `Table` type —
   `table_get64.wast`/`table_set64.wast`/`table_fill64.wast` among
   others). `Raw` preserves an externref/GC entry, or an unresolved
   funcref entry, byte-for-byte; `Func` holds an already-resolved,
   self-contained `FuncRefTarget`. `table.init`/`table.copy` store/move
   `Raw` (unresolved) rather than eagerly resolving via the "declaring
   instance's own context" the spec's call-site-audit table calls for —
   for this slice (single-instance only), "currently executing" and
   "declaring instance" are the same context, so this is behaviorally
   identical to eager resolution, and avoids regressing this crate's own
   `table_init_copy_elem_drop_end_to_end`/`..._traps_on_nonzero_length...`
   unit tests, which intentionally copy SYNTHETIC placeholder indices with
   no backing function at all to test pure bulk-copy mechanics.
   `call_indirect`/`return_call_indirect` resolve a `Raw` entry lazily, on
   read (safe: `wasm-validator` already guarantees `call_indirect` only
   ever targets an actual funcref-typed table).
3. **`func_ref_heap` handles are tagged** (`FUNC_REF_HANDLE_TAG =
   0x8000_0000`), and **`global.set`/GC-typed-check consumers flatten a
   tagged handle back to a raw index before it can escape the current
   call**. Forced by a real, reproduced conformance-baseline regression:
   `ref_func.wast`'s `set-f`/`set-g`/`call-v` sequence writes a
   `ref.func` result into a `(mut funcref)` GLOBAL in one top-level call,
   then reads it back and dispatches it through a table in a LATER,
   separate `invoke` — but `func_ref_heap` is deliberately per-top-level-
   call scratch (reset every call, same as `exception_heap`), and globals
   are explicitly untouched in this slice (still `Rc<RefCell<WasmValue>>`,
   still evaluated via the unchanged `evaluate_const_expr`/`global.get`).
   Untagged values (the pre-existing representation) are always treated
   as "a raw local index, resolve on demand" everywhere a funcref
   operand is consumed (`resolve_ref_operand`, `resolve_table_write_
   value`, `ref_matches_concrete_type`'s funcref branch) — the tag bit is
   the ONLY thing distinguishing a real, live handle from a legacy/
   foreign raw value or a genuine GC heap handle sharing the same
   `WasmValue::Ref(Option<u32>)` representation. `global.set` resolves and
   flattens a tagged operand to its `local_index` (always `Some` in this
   slice) before storing, so a LATER call's `global.get` sees exactly the
   pre-W35 representation. `MAX_FUNC_REF_HEAP_LEN` (1,000,000, mirroring
   `MAX_V128_HEAP_LEN`/`MAX_EXCEPTION_HEAP_LEN`) bounds a WASM loop that
   `ref.func`s/`table.get`s every iteration with no recursion.

### Call sites rewired

- **`ref.func` (0xD2)**: mints/reuses a `FuncRefTarget` via
  `resolve_function_ref_for_dispatch`, pushes a tagged `func_ref_heap`
  handle via `push_func_ref` instead of the raw index directly.
- **`table.get` (0x25)**: reads a `TableElement` from `Table`; `Func`
  mints a fresh handle, `Raw` passes through unchanged.
- **`table.set` (0x26)**: resolves the popped operand via
  `resolve_table_write_value` (tagged → `Func`, untagged → `Raw`
  unexamined) before writing.
- **`call_indirect`/`return_call_indirect` (0x11/0x13)**: reads a
  `TableElement` from the table (resolving `Raw` lazily), dispatches via
  `dispatch_resolved_func_ref` — `call_function`/`pending_tail_call` when
  `local_index` is `Some` (every reachable case), `target.callable.call`
  otherwise (unreachable until slice 3). `call_indirect_type_matches`'s
  `func_index` parameter is now `Option<usize>`.
- **`call_ref`/`return_call_ref` (0x14/0x15)**: resolves the popped
  operand via `resolve_ref_operand`, dispatches the same way.
- **`table.fill`/`table.grow` (0xFC 0x11/0x0F)**: resolve their `Ref`
  operand via `resolve_table_write_value` before calling `Table::fill`/
  `grow`.
- **`table.init` (0xFC 0x0C)**: wraps each `Element.function_indices`
  entry as `TableElement::Raw` (unresolved — see deviation 2 above)
  before writing.
- **`table.copy` (0xFC 0x0E)**: unchanged in shape — `Table::copy_between`
  now moves `Option<TableElement>` instead of `Option<u32>`, no new
  resolution logic.
- **`global.set` (0x24)**: flattens a tagged handle to its raw
  `local_index` before storing (deviation 3 above) — the only opcode
  outside the spec's own call-site-audit table this slice needed to
  touch, and only for this narrow compatibility reason (globals'
  own real `GlobalStorage` redesign is untouched, per spec §7/slice 3).
- **`ref_matches_concrete_type`** (`ref.test`/`ref.cast`'s dynamic
  funcref-type check): resolves a tagged payload back to its
  `local_index` before the `func_type_indices` lookup — found via a real
  conformance regression in `type-subtyping.wast`.

### New types

- **`TableElement`** (new, `pub enum`, `Clone + Debug + PartialEq`): see
  deviation 2. `TableStorage::elements: Vec<Option<u32>>` →
  `Vec<Option<TableElement>>`; `Table::get`/`set`/`fill`/`grow`/
  `copy_between` signatures follow mechanically.
- **`LocalFunctionPlaceholder`** (new, private): the inert `HostFunction`
  a self-resolver-less local `FuncRefTarget` wraps — its own `call` is
  never meant to be invoked (every dispatch site checks `local_index`
  first); if it ever is, it fails with a clean, descriptive error rather
  than silently doing the wrong thing.
- **`WasmExecutionContext::self_resolver: Option<Box<dyn
  SelfFunctionResolver>>`** and **`func_identities: Vec<u64>`** (new
  fields, both default empty/`None` at the one construction site — no
  `WasmExecutionEngine`/`WasmEngineConfig` threading yet, that's slice
  3's `set_func_identities`/`set_self_resolver`, mirroring
  `set_tag_identities`'s exact shape).
- **`FuncRefTarget`**: manual `Debug`/`PartialEq` added (`Rc<dyn
  HostFunction>` has neither) — `PartialEq` compares ONLY `identity`,
  the rule the spec's own call-site-audit table mandates for any future
  funcref equality check.
- **`WasmExecutionContext::resolve_function_ref`** (private, spec-exact)
  and **`resolve_function_ref_for_dispatch`** (private, the lenient
  call-site wrapper — deviation 1).
- **`push_func_ref`/`resolve_ref_operand`/`resolve_table_write_value`/
  `flatten_ref_for_durable_storage`/`dispatch_resolved_func_ref`**
  (private helpers implementing the above).

### Downstream ripple (mechanical)

- `wasm-runtime`'s active-elem-segment application (`instantiate()`) now
  wraps each entry as `TableElement::Raw` before calling `Table::set` —
  see that crate's own CHANGELOG. No new cross-instance logic added
  there; a one-line, purely mechanical type-following fix.

### Verification

- `cargo build -p wasm-execution -p wasm-runtime -p wasm-validator -p
  wasm-conformance --all-targets`: clean (full `--workspace` still hits
  the same pre-existing, unrelated `paint-vm-direct2d` Windows-only
  failure slice 1's own CHANGELOG already noted).
- `cargo test -p wasm-execution`: byte-for-byte identical pass/fail
  counts and test names before and after this slice's mechanical changes
  (verified via `git stash` A/B, matching slice 1's own methodology) —
  610 tests, all passing, both before and after. Plus three NEW targeted
  tests this slice's own verification plan calls for:
  `ref_func_of_an_imported_function_reuses_its_existing_identity_and_
  callable`, `resolve_function_ref_of_a_local_function_with_no_self_
  resolver_is_a_clean_error`, `func_ref_heap_handles_are_intra_call_
  scoped_same_function_different_handles_same_identity`.
- `cargo test -p wasm-runtime -p wasm-validator -p wasm-conformance`: all
  passing, no regressions.
- `cargo run --release --bin wasm_conformance_report -p wasm-conformance
  -- --write-baseline`: regenerated baseline is byte-for-byte identical
  to the committed one (`git diff` empty) — this took TWO real, reproduced
  regressions to reach (`ref_func.wast`'s global/table `call-v` case, and
  `type-subtyping.wast`'s `ref.test`/`ref.cast` funcref checks), both
  root-caused and fixed rather than worked around — see deviation 3 and
  the `ref_matches_concrete_type` fix above. `call_ref.wast`/
  `return_call_ref.wast` specifically re-checked: 100% passing, unchanged.
- `cargo clippy -p wasm-execution -p wasm-runtime -p wasm-validator -p
  wasm-conformance --all-targets -- -D warnings`: clean.

### Security review

Two rounds. Round 1 found one real HIGH finding: `struct.new`/
`struct.set`/`array.new`/`array.new_fixed`/`array.set` wrote a popped
value directly into `gc_heap`-backed storage without flattening a
`func_ref_heap`-tagged handle first — `gc_heap` persists across separate
top-level calls (unlike `func_ref_heap`, reset every call), so a stale
tagged handle written into a funcref-typed struct/array field in one call
could silently resolve to an unrelated, WRONG function in a later call
(the same bug class `global.set`'s own `flatten_ref_for_durable_storage`
call already closed for globals, just not extended to GC fields). Fixed:
all 5 write sites now flatten through the same helper. Round 2: clean,
no remaining or new findings.

**Known, documented, out-of-scope limitation** (raised as INFO in round
1, deliberately not fixed here): `call_function`/`call_typed`'s own
RETURNED results are not flattened before crossing back to the caller —
a funcref-typed top-level call RESULT can still carry a live
`func_ref_heap`-tagged handle. An embedder that captures such a result
and replays it as an argument to a LATER, separate call would hit the
same stale-handle class of bug. Not fixed in this slice because (a) it
requires embedder cooperation to trigger (no code in this repo's own
`wasm-runtime`/`wasm-conformance` does this today — confirmed by the
zero-diff conformance baseline above), and (b) flattening results here
would make this slice's own required verification-plan test (c) (`two
sequential ref.funcs of the SAME function produce two DIFFERENT
handles`) unobservable through the public API. Revisit if a future
embedder need materializes.

