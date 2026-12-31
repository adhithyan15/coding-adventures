# MX04 — Placement with a live buffer budget

The Rust Runtime accepts a caller-sampled budget when planning a MatrixIR
graph. Use `Runtime::plan_with_memory_budget(graph, available_bytes)`
or the equivalent free function with an explicit registry. The map keys are
the runtime's executor IDs. Each value is the number of additional logical
buffer bytes that may be live simultaneously on that executor. An absent
executor has no budget restriction. Zero permits zero-byte buffers. Health
and operation support still come from the registry.

The existing planner supplies the first candidate and its unchanged cost
ranking. The budgeted entry point returns that exact ComputeIR plan when
its allocations fit. If a device's peak exceeds its budget, the runtime
replans with that executor omitted as a compute candidate for this call.
The first over-budget executor in numerical ID order determines the next
exclusion. At most one exclusion is made per registered executor. An
otherwise feasible all-CPU plan is also tried if the retry sequence
excluded a healthy CPU before finding an acceptable placement. If these
candidates fail, the original plan's first budget excess is reported with
the executor ID, required peak and available bytes. This is a bounded
placement heuristic. An error can occur even when another mixed placement
would fit.

Each candidate is measured using the emitted allocation schedule:

- Charge the graph's declared ingress inputs and literal buffers before
  the first operation. CPU input ingress remains CPU memory even if CPU
  compute is excluded.
- Charge each `Alloc` by its declared logical byte size. Each live
  allocation is identified by the pair of executor ID and buffer ID.
- A `Transfer` needs both the source and destination. The destination is
  allocated separately, and the source stays charged until the schedule
  frees it. Changes to a tensor's current residency do not free a buffer.
- Remove a charge only on `Free`. Outstanding output and other live
  buffers remain charged through the end of the graph. The declared
  output bindings themselves cause no additional allocation.
- The budget is inclusive. Check ingress metadata against the tensor table,
  validate tensor byte arithmetic and use checked live-byte sums. Overflow,
  inconsistent metadata and inconsistent allocation events have typed
  failures. The caller's registry, graph, device state, and wire format
  are unaffected by the planning call. An empty snapshot delegates directly
  to ordinary planning.

The measurement is a lower bound on execution memory. It models the logical
buffers in the serial ComputeIR plan and assumes the executor honors their
lifetimes. Backend scratch, allocation granularity, transport staging,
caller-owned buffers, and concurrent executions require separate headroom.
An allocator may change after the caller samples the budget. The planner
neither samples nor reserves memory, so execution must still handle
allocation refusal through the executor protocol.
