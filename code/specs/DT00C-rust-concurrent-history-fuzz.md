# DT00C — Bounded Rust concurrent graph verification

## Checks

Verify both graph representations through direct unit tests, a separate
sequential state model, replayable byte-seeded histories, and real OS threads.
Record each operation's invocation and response order with a separate atomic
clock. Use barriers to create overlap and at least one staggered schedule with
a response-before-invocation precedence edge. Enumerate all legal sequential
permutations of each small history and compare every result plus the final
snapshot with the model. Include an impossible-history negative control that
the checker rejects.

The model stores an independent node set and canonical undirected edge map;
it must not call `Graph` or `ConcurrentGraph` to calculate expected results.
Keep thread counts, operation counts, seed corpus, and join timeouts bounded.
Check copied handles share mutations and detached snapshots remain stable
while a writer runs. A compile-time `Send + Sync` assertion establishes Rust
auto-trait compatibility, and an external crate consumer checks public imports
and graph snapshot use. Test poisoned-lock behavior through a test-only panic
performed while a write guard is held; do not add a public closure API to
induce this state.

## Evidence limit

Finite histories and replayable fuzz are empirical checks, not a general
linearizability, starvation, race-detector, or deadlock proof. SAT/SMT could
encode a fixed finite history's ordering constraints, but direct exhaustive
permutation is simpler for the bounded history size. Do not claim a solver ran
unless the executable and its result are recorded. Distinguish Linux BUILD
runs from inspection of the Windows BUILD script.
