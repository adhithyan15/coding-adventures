# DT00B — Rust synchronized graph owner

## Scope

`ConcurrentGraph` is an opt-in, cloneable owner for the existing Rust undirected
`Graph`. It does not change `Graph`, algorithms, the Rust-backed WASM API, or
the sequential graph contract. Construction chooses `GraphRepr::AdjacencyList`
or `GraphRepr::AdjacencyMatrix` and privately owns `Arc<RwLock<Graph>>`.
Cloning the handle shares that owner. Cloning a `snapshot()` result does not.

## One-step operations

The owner exposes the existing graph's node and edge insertion, removal,
lookup, and enumeration primitives, scalar property bag getters and setters,
`repr`, `size`, and `snapshot`. Each operation takes exactly one read or write
lock for its entire graph action; it returns a `Result` even when the
underlying `Graph` operation cannot fail. Existing `GraphError` results are
preserved inside `ConcurrentGraphError::Graph(GraphError)`. A poisoned lock
returns `ConcurrentGraphError::Poisoned` for both reads and writes. The owner
never silently recovers a possibly partially updated graph or unwraps a
poisoned lock in a public method.

`add_node` and `add_edge` convert every caller-supplied `impl Into<String>` to
an owned `String` before acquiring the lock. Property keys and owned property
bags are likewise prepared before entry. Methods accept no user closure while
holding a guard. A borrowed `&str` remains borrowed only for one synchronous
call. The wrapper uses its private graph methods under the guard; it never
returns a guard, reference, or mutable backing collection.

## Snapshots, traversal, and iterators

`snapshot()` clones the full `Graph` while holding one read guard and returns
the detached value after releasing the guard. This copies the adjacency
representation, node indexes, matrix cells, edge weights, and property bags
as one state. Algorithms and iterators operate on that returned `Graph`; no
algorithm traverses the live owner through separately locked reads. `nodes`,
`edges`, and `neighbors` return owned collections whose iteration needs no
lock and cannot observe later mutations.

A single owner operation is atomic with respect to other owner operations at
the lock boundary. A sequence of owner method calls is not a transaction.
Fairness, starvation avoidance, panic safety, and deadlock freedom beyond the
owner's single-lock discipline are not promised. The standard `RwLock` may
favor readers or writers according to the platform.

## Error and compatibility policy

`ConcurrentGraphError` is a new public type with `Poisoned` and `Graph`
variants; it implements `Display` and `Error`. It is separate from
`GraphError`, so existing exhaustive matches and sequential signatures stay
source compatible. `new` and handle `clone` do not acquire a lock. Graph
mutations run only through synchronized methods, and an `Arc` handle never
exposes the inner lock or graph. Both representations preserve the existing
zero-weight and self-loop behavior.
