## [0.9.100] - 2026-09-07 - `any.convert_extern`/`extern.convert_any` real conversion semantics (W39 slice 3)

Per `code/specs/W39-wasm-gc-ref-eq-cast-br-on-cast.md`, slice 3 of 5.

**`0xFB 0x1A`/`0x1B` execution handlers added.** The spec's own Design
section proposed a pure identity pass-through (pop one value, push it
back unchanged) on the theory that `WasmValue::Ref(Option<u32>)` carries
no "which hierarchy" tag anyway. **Corpus re-verification found this is
wrong, not just conservative**: `ref.test`/`ref.cast`'s own dynamic check
(`ref_matches_abstract_heap_type`) infers a value's runtime kind from its
representation SHAPE, so a converted value must actually change shape
for that check to answer correctly afterward -- `ref_test.wast`'s own
"Abstract Types" module requires an `any.convert_extern`'d value to match
`any` but NOT `eq`, and an `extern.convert_any`'d value to match `extern`
UNCONDITIONALLY even when its origin was an i31/struct/array. A pure
pass-through gets both wrong (proven live: 5 real `assert_return` FAILs,
not NYS, the first time this was tried).

**New `GcObject` variants: `ExternOrigin(WasmValue)` / `AnyOrigin(WasmValue)`.**
`any.convert_extern` boxes a genuinely extern-origin reference into a
fresh `ExternOrigin` heap entry (skipped for null, which stays null with
no allocation); `extern.convert_any` boxes an i31/struct/array value into
a fresh `AnyOrigin` entry the same way. `ref_matches_abstract_heap_type`
now recognizes both directly: `Eq` matches only `Struct`/`Array` (never
`ExternOrigin`); `Any` matches `Struct`/`Array`/`ExternOrigin`; `Func`/
`Extern` matches everything NOT in that set (covering a raw/never-
converted externref/funcref handle, a dangling handle, AND `AnyOrigin`).
A round trip through BOTH conversions UNWRAPS instead of double-boxing --
`any.convert_extern` on an `AnyOrigin`-boxed value recovers the original
value verbatim; `extern.convert_any` on an `ExternOrigin`-boxed value
recovers the original raw handle verbatim -- preserving the real spec's
own "same underlying reference" identity guarantee exactly, not just
approximately. `GcObject::children()` (the mark-sweep collector's own
root-walk helper) exposes BOTH as a one-element slice via `std::slice::
from_ref`, so whatever `WasmValue` either wraps stays reachable for as
long as the box itself is.

**Security review finding, fixed before push**: an earlier revision of
this same change stored `ExternOrigin` as a bare `u32` (not a
`WasmValue`), reasoning that a raw externref identity is "never a real
`gc_heap` reference" so has nothing to trace -- true only for a
WELL-TYPED program. This crate's own validator does not reject `any.
convert_extern` applied to an operand that ISN'T genuinely `externref`-
typed (matching its own established looseness for this whole GC
instruction family), so an out-of-spec module could hand a REAL struct/
array `gc_heap` handle to `any.convert_extern`; with the bare-`u32`
design, `children()` returned `&[]` for that box, so the mark-sweep
collector would treat the original object as unreachable and reclaim it
-- a real object-identity confusion (a later round trip, or an unrelated
allocation reusing the freed slot, could read a DIFFERENT live object
under the original one's identity), not merely a wrong-answer bug. Fixed
by storing the full `WasmValue` in `ExternOrigin` (the same shape
`AnyOrigin` already used) and tracing it uniformly in `children()` --
tracing a genuinely opaque, non-`gc_heap` identity costs nothing (`mark`'s
own bounds check already no-ops on an out-of-range index), while a real
reference now stays correctly reachable.

**`ref_matches_concrete_type`** gained a `Some(GcObject::ExternOrigin(_))
| Some(GcObject::AnyOrigin(_)) => false` arm (a converted value is never
a genuine instance of any CONCRETE struct/array type) -- required for
exhaustiveness once `GcObject` grew the two new variants, and correct on
its own terms besides.

See `wasm-conformance`'s own CHANGELOG for the collision this exposed in
the test harness's own `(ref.extern n)` handle numbering (a separate,
pre-existing representational gap this slice's corpus re-verification
surfaced, fixed entirely within that crate, not here) and the exact
corpus delta.

Per `code/specs/W39-wasm-gc-ref-eq-cast-br-on-cast.md`, slice 2 of 5.

**`ref_matches_concrete_type`, extended (Design §2a)**: the struct/array
branch was a documented stub (`ctx.gc_heap.get(payload).is_some()`, "any
live struct matches any concrete struct type") since the engine only ever
allocated one struct shape (`$LispyPair`). It's now a real nominal check,
reading `GcStruct`/`GcArray`'s own `type_idx` field (already populated by
`struct.new`/`array.new`) and running it through the exact same
`nominal_subtype_chain` call the funcref path already makes -- no new
subtyping algorithm.

**New: `AbstractHeapType` + `ref_matches_abstract_heap_type` +
`i31_matches_abstract_heap_type` (Design §2b)**: dynamic structural tests
for a bare abstract heap-type immediate (`i31ref`, `eqref`, `structref`,
`arrayref`, `anyref`, `funcref`, `externref`, the four bottom types, `exn`)
-- recognized by `AbstractHeapType::from_byte` peeking the decoded
immediate for one of `wasm-wast-parser::parse_ref_null_heap_type`'s twelve
established tag bytes (`0x69..=0x74`), reused verbatim, not reinvented.
This check runs BEFORE the existing `any_declares_subtyping` early-return
gate (not after) -- that gate exists to preserve pre-W33 behavior for
modules with no `sub` clause, but "is this value an i31" is a structural
question, independent of whether the module declares any nominal
subtyping at all; the vendored `ref_test.wast`/`ref_cast.wast` "Abstract
Types" module declares no `sub` clause anywhere yet still requires real
per-hierarchy discrimination.

A live i31 value is carried as `WasmValue::I32`, never `WasmValue::Ref`
(see `pop_i31_payload`'s own doc comment) -- the `0x14`-`0x17` opcode
handlers now special-case an `I32` operand against an abstract tag via
`i31_matches_abstract_heap_type` (matches `i31`/`eq`/`any`, never a
concrete type or any other abstract tag), since it can never reach
`ref_matches_concrete_type` as a `Ref` payload at all.

**Real bug found and fixed: `type_idx < ctx.types.len()` was an unsound
func-vs-struct/array disambiguation.** This crate's pre-W39 rule assumed
every declared function type occupies a lower flat type-section index
than every struct/array type -- true only by accident for the one
pre-existing consumer (McCarthy `pair?`). `wasm-wast-parser` in fact gives
every declared type, struct included, its own slot in `types` too (an
unused dummy `FuncType`), so a module declaring struct types BEFORE any
function needs a fresh signature registered (real corpus case:
`ref_test.wast`'s "Concrete Types" module, eight struct types before its
functions' shared `() -> ()` signature) ends up with LOW struct type
indices that the old length check would misclassify as function types --
caught by this slice's own corpus re-verification (`test-sub`/
`test-canon` both trapped "unreachable" until fixed), not assumed. Fixed
by adding `WasmExecutionContext::type_kinds`/`WasmExecutionEngine::
set_type_kinds` (mirroring `wasm_types::WasmModule::type_kinds` exactly)
and a new `type_idx_is_struct_or_array` helper that consults it directly
when the embedder set it, falling back to the old length heuristic
otherwise (empty `type_kinds`, e.g. a hand-built unit test that predates
this field, keeps its exact old behavior -- zero regression risk).

**`ref.eq`/`ref.test`/`ref.cast`'s own type-immediate decode loop**: no
consumption change needed -- every one of the twelve abstract tag bytes
has its LEB128 continuation bit clear, so `decode_leb_u32` already reads
exactly one byte for an abstract tag with zero decode-loop changes;
`AbstractHeapType::from_byte` makes the concrete-vs-abstract distinction
at USE time, not decode time. Comment-only update to document this.

**Known, documented limitation**: `AbstractHeapType::from_byte` cannot
distinguish a genuinely abstract tag byte (`0x69..=0x74`) from a real
concrete type index that happens to fall in that same numeric range (a
module with 105+ GC types) -- the encoder still emits a concrete index as
a bare unsigned LEB128, matching the pre-existing convention Design §2a
deliberately keeps unchanged. No vendored corpus module comes anywhere
close to this many types.

**Corpus impact** (`cargo run --release --bin wasm_conformance_report`,
before/after `tests/fixtures/testsuite-status.json`, diffed
programmatically across all 257 files -- exactly 3 files changed, zero
regressions anywhere else):
- `i31.wast`: 46 -> 42 NYS (-4; the 4 in-scope directives Correction 1
  predicted, all a bare `(ref.cast i31ref ...)`). The remaining 42 are
  explicitly out of scope (a flat-form `table.size $table` parsing gap,
  and an inline table-initializer expression gap -- both pre-existing,
  unrelated to this spec).
- `ref_test.wast`: 71 -> 68 NYS (-3: 1 module + 2 `assert_return`
  directives -- the ENTIRE "Concrete Types" module, closed). The
  remaining 68 all live in the file's OTHER module ("Abstract Types"),
  which fails to parse at all because its own `init` function calls
  `any.convert_extern`/`extern.convert_any` -- neither is wired into
  `wasm-wast-parser`'s text parser yet (W39 slice 3, a separate,
  independent concern this slice does not touch).
- `ref_cast.wast`: 45 -> 42 NYS (-3: same shape as `ref_test.wast` --
  the file's "Concrete Types" module's 1 module directive + 2 bare
  `invoke` actions fully close; its OTHER module, "Abstract Types", is
  blocked by the identical `any.convert_extern` dependency).
- `ref_eq.wast`/`type-subtyping.wast`: unchanged (0 delta) -- confirms an
  earlier, REVERTED attempt at this slice (widening `wasm-wast-parser`'s
  shared `parse_value_type` instead of handling `ref.test`/`ref.cast`'s
  own new heap-type forms locally) is NOT present in the final diff; that
  attempt regressed 3 of `ref_eq.wast`'s own `assert_invalid` directives
  by letting previously-unparseable `(ref func)`/`(ref extern)`/`(ref
  null any)` param declarations parse when they shouldn't have (see
  `wasm-wast-parser`'s own CHANGELOG for the full story).

Total aggregate NYS across the full corpus: 621 -> 611 (-10, exactly
4+3+3), zero new `Fail`/`Trap` outcomes anywhere.

