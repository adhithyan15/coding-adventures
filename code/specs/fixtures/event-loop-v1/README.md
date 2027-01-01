# Event Loop Conformance Corpus (`event-loop-v1`)

Language-neutral conformance corpus for the authority-free, pluggable
`EventLoop` core (`ControlFlow`, `EventSource`, `StopHandle`, `EventLoop`).
Clocks, OS sleeps/yields, threads, processes, and native reactors stay outside
this portable fixture.

## Frozen Semantics

Each `run` (and `runBounded`) resets `stopped = false` on entry and loops:

1. **Stop / Iteration Check**: At the top of each iteration, if `stopped` is
   true return cleanly. Otherwise, if `iterations >= maxIterations`, fail with
   `iterationBudgetExceeded`.
2. **Collect Phase (Barrier)**: Poll every registered source in registration
   order, appending all returned events into a local queue before dispatching
   any event. Enforce `queueLength <= maxQueueEvents`.
3. **Dispatch Phase**: Deliver each queued event to every registered handler
   in registration order. Returning `Exit` stops `run` **immediately**
   (suppressing remaining handlers for the same event, remaining queued events,
   and idle). Calling `stop` (via loop or `StopHandle`) sets `stopped = true`,
   allowing the already-collected queue to finish dispatching before exiting at
   the top of the next iteration.
4. **Idle Phase**: When the collected queue is empty, invoke the optional
   injected idle hook (default no-op; no OS sleep or thread yield).

## Files

- `schema.json` — JSON Schema for `cases.json`.
- `cases.json` — 26 declarative finite mock-source/handler trace vectors.
- `CHANGELOG.d/` — Sharded CI-S20 changelog entries.
