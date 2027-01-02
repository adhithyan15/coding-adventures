# event-loop (Kotlin)

Pure, bounded, authority-free generic Kotlin (JVM 21) event loop conforming
to all 26 vectors in `code/specs/fixtures/event-loop-v1/cases.json`, zero
runtime dependencies, `capabilities: []`.

## 5-Class Security Showcase

1. **CWE-400 (Unbounded Resources / Infinite Loop)**: Enforces
   `MAX_SOURCES = 1024`, `MAX_HANDLERS = 1024`, `MAX_QUEUE_EVENTS = 65,536`,
   `MIN_ITERATIONS = 1`, `DEFAULT_MAX_ITERATIONS = 100,000`, and
   `MAX_ITERATIONS_LIMIT = 1,000,000`.
2. **CWE-20 (Null-Input & Callback Contract Validation)**: Rejects `null`
   `idleHook`, `EventSource`, `EventHandler`, polled event list, or returned
   `ControlFlow` with typed `InvalidInputException` (never raw
   `NullPointerException`).
3. **CWE-362 / Snapshot Isolation**: Each iteration snapshots registered
   sources and handlers in insertion order so mutations during poll/dispatch
   cannot cause `ConcurrentModificationException` or violate the barrier
   collect -> dispatch -> idle contract.
4. **CWE-834 (Cooperative Cancellation Reset)**: `run()` / `runBounded()`
   resets `stopped = false` on entry so prior `stop()` / `StopHandle.stop()`
   does not silently skip subsequent runs; `stopped` is checked before the
   iteration budget check on each tick.
5. **CWE-209 (Information Disclosure)**: Closed `sealed`
   `EventLoopException` hierarchy with 6 subclasses emitting static
   payload-blind diagnostic strings.

## Verification

- All 26 `event-loop-v1` conformance vectors via `StrictJson`
- 5-Class Security Showcase unit tests
- 200-case `SplitMix64` property tests + 10,000-iteration fuzz loop
- `gradle test check` with `allWarningsAsErrors = true` and JaCoCo line coverage >= 95%
