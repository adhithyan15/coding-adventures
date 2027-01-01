# MX04 — Observe CPU compute operations

A CPU executor can emit events during an ordinary graph dispatch.
Configure a one-way observer with `CpuExecutor::new().with_compute_observer(..)`.
The callback receives the job identifier, placed operation index and phase.
It returns no data to the executor. A caller can keep a trace or measure
elapsed host time outside the library. The callback runs under the dispatch
lock and must return promptly without panicking or calling the same executor.

Emit Start immediately before each Compute operation and Finish immediately
after it returns. Finish reports whether the operation succeeded. The index is
the same placed operation index used in protocol timing results. Compute's
buffer lookup, decoding, kernel and encoding occur between the events.
Graph preflight, separate allocations and transfers, transport, and queue
wait are outside that interval.

When preflight refuses or a Compute operation is assigned to another executor,
there is no event for the refused operation. If an operation fails after Start,
emit unsuccessful Finish and return the existing dispatch error. No later
operation emits any events. Earlier observations can exist before a later
failure. The dispatch response determines success of the whole graph.

A standard executor has no observer. Protocol timings keep their shape and
zero durations. The library never obtains a clock or accepts timing input.
