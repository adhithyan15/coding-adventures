# matrix-metal

First specialised executor for the matrix execution layer.  Lowers a
subset of MatrixIR ops to MSL kernels and dispatches them on Apple's
Metal GPU.

## What works in V1

| Op | F32 | U8 | I32 |
|----|-----|-----|-----|
| Neg, Abs, Sqrt, Exp, Log, Tanh, Recip | ✓ | — | — |
| Add, Sub, Mul, Div, Max, Min, Pow | ✓ | — | — |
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
- **Capability fallback works.**  Casts and reductions in the middle
  of a graph route to CPU silently.

All without any user-facing change.  `image-gpu-core` and the
`instagram-filters` CLI inherit the speedup automatically — sepia /
greyscale / colour-matrix on a 4K image now runs the matmul portion
on the GPU.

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

## Buffer lifecycle

`BufferStore` owns `MetalBuffer` objects keyed by `BufferId`.  Apple
Silicon's unified memory means the buffer is both GPU-visible and
CPU-readable — `as_slice()` and `as_slice_mut()` work directly without
explicit transfers.

The executor groups consecutive GPU passes in a Metal command buffer. Host
buffer access and successful graph completion wait for the recorded work.
The pass and retired-buffer limits are specified in
[MX03 Metal command batching](../../../specs/MX03-metal-command-batching.md).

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
- **Reductions** (`ReduceSum`, `ReduceMax`, `ReduceMean`) — needs
  threadgroup reduction kernels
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

Slice and Concat move F32 storage words across any axis of a rank 1–4 tensor.
Their checked layout plans preserve signed zeros and NaN payloads. Empty
operands add no compute dispatch, and shape movements use the same command
completion path as the rest of the graph.

## Isolated execution on a selected Metal device

`MetalExecutor::run_isolated_graph` accepts a bounded F32 MatrixIR graph
and borrowed little-endian input bytes in declaration order. It returns
owned output bytes in declaration order and the count of completed native
command buffers. An inference manifest can supply the names for those
same positions. This entry point uses only the selected Metal device.

The run owns its buffer store. A materialized literal can populate a
fresh, untouched allocation while earlier kernels are being recorded.
The ordinary request API retains its host fences and raw buffer behavior.
See [MX03 isolated execution](../../../specs/MX03-metal-isolated-region.md)
for admission limits, output publication, and allocation lifetime rules.
