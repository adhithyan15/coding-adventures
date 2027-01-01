# Neural VM v2 design

Neural VM v2 lowers a typed training graph into plans that can change placement
and storage residency at durable boundaries. The separate v1.0 release
preserves 395 evidence inputs at `e77844ce4b46e15e02481fecc2b7b27352c5ff97`.

## Continuation contract

A continuation binds the graph, numerical profile, weights and optimizer
digests, data cursor, RNG state, optimizer step, sub-step cursor and
compression residual digest. A sub-step journal additionally binds the
partial gradient and its reduction order, completed sample ranges, pending
page roster and schedule boundary. Recovery starts from the last complete
authority and consumes each micro-batch and dropout mask once.

A layer can stage new pages as soon as its finalized gradient becomes
available. Preserve old weights for outstanding adjoints. Only the complete
validated roster advances the logical optimizer step. Reconcile uncertain
publication against the authoritative generation before retry. Numerical
profiles bind storage, accumulation, reduction, rounding, RNG, optimizer
order and tolerance. Precision or optimizer changes outside that contract
require an explicit profile transition with independent replay.

## Milestone 1 · Local data plane and Transformer kernels

- Extend `executor-protocol/src/local_buffer_pool.rs` with borrowed byte views
  over the existing ticket, checked extent and settled allocation. This is the
  first executable slice. The separate, reviewed scratch-pool path in
  `executor-protocol/src/buffer_pool.rs` owns reusable executor scratch.
- Start native integration with Metal-owned shared storage, then add
  application-injected page-aligned mapping and import adapters. Connect
  `matrix-cpu/src/buffers.rs`, `matrix-metal/src/buffers.rs`,
  `metal-compute/src/lib.rs` and `matrix-cuda/src/lib.rs` through an explicit
  import interface and completion receipt. Validate alignment at import and
  retain backing through native completion. Count copied bytes, imported
  bytes and pinned buffers separately. Extend the pool's admission model
  before allowing it to manage payloads above its current 64 MiB limit.
- Define FP16 and BF16 in `matrix-ir/src/tensor.rs` with graph and wire
  admission in `matrix-ir/src/{validate,wire}.rs`. Propagate actual byte sizes
  and capabilities through `compute-ir/src/{validate,wire}.rs` and
  `executor-protocol/src/{messages,wire}.rs`. Qualify shared conversions in
  `fp-arithmetic/src/{ieee754,fma}.rs`, including subnormal rounding. Use
  `matrix-cpu/src/eval.rs` as the scalar comparison path. Register Arm,
  Accelerate, Metal and CUDA formats only after conversion, accumulated
  results and committed updates match the stated oracle on small shapes.
- Add 8-bit AdamW moment and BAdam profiles beside
  `neural-framework/src/paged_state.rs` and its manifest codec. Bind scales,
  master weights and active block schedule to the checkpoint. Validate
  each profile against its own update rule. BAdam visits all blocks
  across a declared rotation.
- Lower typed patterns through `matrix-runtime/src/planner.rs` into
  `compute-ir/src/graph.rs`. Qualify RMSNorm, RoPE, SwiGLU, online-softmax
  attention with row log-sum-exp and tile recomputation for backward,
  then vocabulary-tiled cross-entropy. Compare outputs, adjoints and full
  updates to unfused CPU and an independent reference before scaling.
  Replay the v1.0 Table 6 fixture in
  `decoder-byte64/spill-batch-probe/src/{native,tape,model,main}.rs`.
  Use `decoder-arena-integrated-table3/native/src/{arena,adjoints,checkpoint}.rs`
  for resident stage boundaries and page publication. The current stage
  invocation still allocates, uploads and downloads through MX03. Move a
  fixed CPU graph onto borrowed resident inputs and outputs before introducing
  an external native-memory import.

## Milestone 2 · Verified gears

Use `matrix-ir/src/{graph,tensor}.rs` for shapes,
`compute-ir/src/{graph,placement,placement_score}.rs` for placed flow and
movement, and `matrix-runtime/src/{memory_budget,cost,planner,runtime}.rs`
for an injected machine profile and immutable gear ladder. Tile the
micro-batch, layer, sequence and column axes when admission and the
numerical profile permit it. Record explicit liveness, copy overlap,
scratch and reservations. Replay bounded solver witnesses against emitted
resident, co-tenant, layer-streamed and survival schedules. For the 12-block
fixture, require full-update parity and separately check allocator high-water
under each cap. Refuse an update when the smallest legal tile cannot fit.

## Milestone 3 · Runtime adaptation

Add application-injected memory, thermal, link and latency observations to
the request-boundary policy in `matrix-runtime/src/runtime.rs`. Keep memory
feasibility, shared bandwidth and timing confidence separate. Downshift at a
legal journal boundary under pressure and upshift after a sustained calm
interval. Apply transfer-vs-compute costs before offloading. Use canary
error metrics for precision promotion and persist error-feedback residual
state with the worker and request.

Add a versioned lease and request ledger in `executor-protocol` using its
transport interface. The separate v1.0
`neural-vm-paper/distributed-training/binary_rpc.py` witness validates its
22-byte header before body reads. Preserve both existing protocol contracts.
Exercise lease yield, repeat acknowledgement, dropped replies and stale
completions against the authoritative optimizer generation.

## Milestone 4 · Scale witnesses

Build the 125M validation rung before the dense and routed 1.1B fixtures.
Bind mapping from bounded SafeTensors inputs to MatrixIR tensors at the
application boundary, with versioned weights and optimizer layouts in
`neural-framework`. Derive parameter counts from the typed graph. Require
completed updates under injected pressure, reopen parity, measured peak
allocated bytes and RSS, physical device memory, disk and network traffic,
and fixed-work timing. Record held-out loss as an empirical outcome.
Report simulated limits, native edge runs and physical multi-host runs
separately.
