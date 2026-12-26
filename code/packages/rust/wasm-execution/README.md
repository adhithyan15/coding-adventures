# wasm-execution

WebAssembly 1.0 wasm-execution.

As of 0.3.0 it executes the **WasmGC** value-model opcodes (LANG77 / McCarthy
L3b-3a), so the McCarthy-Lisp → wasm value model can be *run* in-repo, not just
emitted:

- **`i31.new` / `i31.get_s`** (0.2.0) — integer boxing; an `i31ref` is carried
  as its `i32` payload on the value stack (box/unbox are stack-identity no-ops).
- **`struct.new` / `struct.get` / `struct.set`** and **`ref.null` / `ref.is_null`**
  (0.3.0) — a GC object heap backs the lisp **cons cell** (`$LispyPair`).
  References are a new `WasmValue::Ref(Option<handle>)` (`None` = null = lisp
  `nil`). `(CAR (CONS 7 9))` executes to `7`.  Register struct field counts via
  `WasmExecutionEngine::set_struct_field_counts` (the parser will supply these
  automatically in L3b-3a-3c).
- **`ref.test` / `ref.test null`** (0.4.0) — the WasmGC type-test op that
  McCarthy `pair?` lowers to: pop a reference, push `i32 1` if it is a (non-null)
  `$LispyPair` struct reference, else `0`. `pair?(cons)` → 1; `pair?(atom)` and
  `pair?(nil)` → 0.
- **Real garbage collection** (0.6.0, W04) — the object heap is a real
  mark-and-sweep collector, not an append-only arena: unreachable objects
  are reclaimed and their slots reused, so a long-running loop or recursive
  program no longer grows the heap without bound. Precise, cycle-safe root
  scanning (globals, locals, every suspended caller frame, the operand
  stack) with no per-type schema needed — a `GcStruct` field is a tagged
  `WasmValue`, self-describing as a reference or not. Checked at loop
  back-edges and calls (mirroring the same "safepoints" convention the
  native-AOT collector uses), with an adaptive object-count threshold
  mirroring `gc-core::FlatHeap`'s heuristic. Compaction is explicitly out of
  scope — a `Ref` handle is a `Vec` index, so relocating objects would need
  rewriting every handle-holding location instead of just this collector's
  own bookkeeping. See `code/specs/W04-wasm-gc.md` and
  `WasmExecutionEngine::gc_live_object_count()` / `gc_profile()`.

All GC failure modes (null dereference, out-of-range field, missing arity,
unknown opcode, or a handle to an already-collected object) are clean
traps, never panics.

- **`ref.func` / `table.get` / `table.set`** (0.6.8, WASM17) — the
  reference-types proposal's `funcref` value now moves through tables and
  standalone references, not just the implicit table element type:
  `ref.func $f` pushes a non-null `funcref` for a function by index;
  `table.get`/`table.set` are thin wrappers around the pre-existing
  `Table::get`/`Table::set` methods. All three reuse the same
  `WasmValue::Ref(Option<handle>)` representation `ref.null`/`ref.is_null`
  already use — only the *static* type (tracked by `wasm-validator`)
  distinguishes a `funcref` from an `anyref` from a `structref`. See
  `code/specs/W08-wasm-funcref-externref.md`.

## Step budget

A WebAssembly program may loop forever. `set_step_budget` bounds the number of
instructions each top-level call may dispatch, and exhausting it is a typed
error, not a hang:

```rust,ignore
use wasm_execution::{Limit, StepBudget};

engine.set_step_budget(StepBudget::Limited(1_000_000));
let error = engine.call_function(0, &[]).unwrap_err();
assert_eq!(error.limit, Some(Limit::StepBudget { budget: 1_000_000 }));
```

The default is `StepBudget::Unlimited`. See `src/budget.rs` for what counts as
a step.

## Unsafe code and host APIs (inventory)

[LANG110](../../../specs/LANG110-iir-strict-machines.md) SM05 and SM05a require
a strict machine to hold no `unsafe` and no ambient host access. This crate does
not meet that yet. The inventory, and where each item should go:

| Where (`src/lib.rs`) | What | Why it is there | Proposed home |
|---|---|---|---|
| `LinearMemory::copy_between`, `Table::copy_between`, and their call sites in the `0xFC` handler | `unsafe fn` over raw pointers | `memory.copy`/`table.copy` may name one object twice, so two references would alias | Delete the `unsafe`: index the context's `Vec` and compare indices (same index: copy within one borrow) |
| `WasmExecutionContext.memories`/`.tables` and every dereference (`get_memory_at`, `get_table`, `memory.size`, `memory.grow`, SIMD, host-call memory argument) | `*mut LinearMemory`/`*mut Table` | the context borrows the engine's boxed storage for one call | Delete: move the `Box`es into the context and move them back, as `host_functions` already is |
| `AssertSend`, the two derefs of `vm_ptr`/`ctx_ptr`, `std::thread` spawn, `thread_local!` depth, `catch_unwind` | `unsafe impl Send`; a thread per top-level call | recursion needs a known 16 MiB stack (`MAX_CALL_DEPTH`) | Preferred: make calls non-recursive (an explicit frame stack), which removes the thread and the `unsafe`. Otherwise a `wasm-stack` crate exposing `run_on_big_stack`, listed on the UI10 allowlist |
| `NEXT_INSTANCE_ID` | process-wide `AtomicU64` | unique exception identity | Not host authority; keep, or inject an id source |
| `HashMap` | std's randomly seeded hasher (OS entropy) | control-flow map | `BTreeMap` or a fixed hasher |

`src/gc.rs` and `src/budget.rs` hold neither. The dependency `gc-core` contains
`unsafe` (`flat_heap.rs`), so SM05a needs it on the allowlist or the profile
types this crate uses moved out of it. No `std::fs`, clock, environment,
network, process or stdio use.

## Dependencies

- gc-core (W04 — `GcProfile`/`GcCycleStats` diagnostics for the object-heap collector)
- wasm-leb128
- wasm-types
- wasm-opcodes
- wasm-module-parser
- virtual-machine

## Development

```bash
# Run tests
bash BUILD
```
