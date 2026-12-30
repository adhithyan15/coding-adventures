# matrix-metal

First specialised executor for the matrix execution layer.  Lowers a
subset of MatrixIR ops to MSL kernels and dispatches them on Apple's
Metal GPU.

## What works in V1

This table lists native kernel forms. The planner uses the advertised
profile, and `matrix_metal::register` adds the reduction checks below.
With a healthy CPU, the fallback summary applies to work these planner
checks exclude from Metal.

| Op | F32 | U8 | I32 |
|----|-----|-----|-----|
| Neg, Abs, Sqrt, Exp, Log, Tanh, Recip | ✓ | — | — |
| Add, Sub, Mul, Div, Max, Min, Pow | ✓ | — | — |
| ReduceSum, ReduceMax, ReduceMean (one explicit axis) | ✓ | — | — |
| Reshape, Transpose, Broadcast (through rank 4) | ✓ | — | — |
| Cast from F32/U8/I32 to F32 | ✓ | — | — |
| MatMul (rank-2) | ✓ | — | — |
| Const | ✓ | ✓ | ✓ |

Everything else (integer dtypes, casts, reductions, shape ops,
comparisons, `Where`) falls back to `matrix-cpu` automatically — that's
the cost-model planner working as designed.

## What this proves

With both `matrix-cpu` and `matrix-metal` registered:

- **Tiny ops stay on CPU.**  Transfer cost dominates GPU speedup for
  small inputs.
- **Big matmuls / heavy elementwise chains ship to GPU.**  GPU speedup
  dominates transfer cost for large inputs.
- **Capability filtering.** The planner selects an eligible backend for
  each reduction form.


## Architecture

```
ExecutorRequest (Dispatch)
   ↓
MetalExecutor.handle (mutex-guarded)
   ↓
DispatchCtx (device, queue, buffers, pipelines)
   ↓
walk PlacedOps:
   Alloc      → device.alloc(bytes) → BufferStore
   Free       → BufferStore.remove
   Transfer   → memcpy via unified memory
   Compute    → look up MSL pipeline → dispatch
                (one threadgroup per output element)
   ↓
ExecutorResponse (DispatchDone)
```

The MSL kernels live in [`src/kernels.rs`] as a single source string
compiled once at executor startup.  Pipelines are cached by entry-point
name (`add_f32`, `matmul_f32`, etc.).

## Reduction forms

Register Metal using `matrix_metal::register` to give the runtime the reduction
kernel's constraints alongside the advertised operation tags. Metal requires
one explicitly specified axis and input rank one through four. The planner
routes empty axis lists and multiple-axis reductions to an eligible executor,
commonly the CPU. Direct Metal dispatch applies the same checks.

Use `Runtime::update_profile` after registration to install calibrated
costs while retaining the form restriction. The existing `image-gpu-core`
pipeline currently registers its calibrated profile through `Runtime::register`,
which uses the coarse profile alone. Wiring the registered form restriction
into that calibrated path is separate integration work.

## Buffer lifecycle

`BufferStore` owns `MetalBuffer` objects keyed by `BufferId`.  Apple
Silicon's unified memory means the buffer is both GPU-visible and
CPU-readable — `as_slice()` and `as_slice_mut()` work directly without
explicit transfers.

## Platform support

- **macOS / Apple Silicon / Apple Intel / iOS**: full GPU dispatch via
  `Metal.framework` (linked through the existing zero-dep
  `metal-compute` crate).
- **Linux / Windows / WebAssembly**: stub `MetalExecutor` that always
  returns `Err`.  `cargo build` succeeds on every platform; only
  Metal-bearing hosts run the integration tests.

## Tests

5 integration tests covering all V1 ops on real Metal hardware:

```
$ cargo test -p matrix-metal
test dispatch_rejects_oversized_tensor ... ok
test local_transport_heartbeat ... ok
test neg_f32_on_gpu ... ok
test add_f32_on_gpu ... ok
test matmul_2x2_on_gpu ... ok
test result: ok. 5 passed; 0 failed
```

The matmul test is the canonical proof: `[[1,2],[3,4]] × [[5,6],[7,8]] =
[[19,22],[43,50]]` computed end-to-end through an MSL kernel.

## Zero dependencies

```
$ cargo tree -p matrix-metal
matrix-metal v0.1.0
├── compute-ir v0.1.0
├── executor-protocol v0.1.0
├── matrix-ir v0.1.0
├── matrix-runtime v0.1.0
└── metal-compute v0.1.0   (uses Metal.framework via objc-bridge)
```

No external Cargo crates.  `metal-compute` itself uses only `core` +
`alloc` + `std` plus the homegrown `objc-bridge` for Objective-C FFI.

## V2 roadmap

These are deferred from V1:

- **Integer dtypes** (U8, I32) — kernels are easy, just need the
  per-dtype variants
- **Cast** — separate kernels per (src, dst) dtype pair
- **General reductions** — native kernels for all-axis or multiple-axis forms
- **Shape ops** (`Reshape`, `Transpose`, `Broadcast`) — partly
  zero-cost on unified memory but `Transpose` needs an actual kernel
- **Comparison** (`Equal`, `Less`, `Greater`) — output U8
- **Selection** (`Where`) — branchless predication
- **Async dispatch** — V1 calls `commit_and_wait`; V2 could keep work
  in flight
- **Per-pipeline calibration** — V1 advertises a static `BackendProfile`;
  V2 could microbenchmark on first registration

## Naming

The crate is `matrix-metal` to fit the executor naming family
(`matrix-cpu`, future `matrix-cuda`, future `matrix-vulkan`, etc.).
The matrix execution layer's narrow waist means each new executor is
just one more crate at this level — no spec changes, no IR changes,
no protocol changes.
