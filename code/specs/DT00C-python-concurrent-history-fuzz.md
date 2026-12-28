# DT00C — Randomized concurrent histories for Python DT00

## Scope

This verification profile adds deterministic randomized call/response histories
for `ConcurrentGraph`. It does not change graph production code or the public
API. Every generated history is independently checked against a small sequential
state specification for both adjacency-list and adjacency-matrix owners.

## History model

Each history contains a fixed, bounded number of calls selected from node
insertion, edge insertion, edge-weight update, edge removal, node/edge reads,
and detached snapshot reads. Calls execute on separate worker threads released
by one start barrier. Invocation and response stamps are assigned under a
separate clock lock. The sequential checker enumerates operation permutations
and rejects any permutation that violates a response-before-invocation real-time
precedence or any recorded result/error.

The reference state is an independent node set and canonical undirected-edge
map. It does not call `Graph` or `ConcurrentGraph`. Edge insertion creates both
endpoints, stores its exact weight and generated label, edge-weight setting
requires an existing edge and stores a float, and edge removal requires an
existing edge. Reads return membership, weight, or a fully detached normalized
snapshot of nodes and edge metadata. Final owner snapshots must also match the
reference state reached by at least one legal history ordering.

## Replay and bounds

Seeds and the generated call descriptions are included in assertion context so
failures can be replayed. A fixed tiny history is checked exhaustively across
all operation schedules. A negative-control history with a read returning a
value impossible before a later insertion must be rejected. Thread joins and
barrier waits have explicit timeouts; the randomized corpus has fixed seed and
history-count limits and uses only the standard library.

The tests complement existing barrier races, the controlled linearizability
history, and sequential-model fuzzing. They do not claim unbounded
linearizability, coverage-guided fuzzing, or free-threaded interpreter evidence.
