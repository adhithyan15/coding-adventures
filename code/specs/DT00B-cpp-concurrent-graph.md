# DT00B — C++ synchronized graph owner

## Scope and representation

`ca::graph::ConcurrentGraph` is an opt-in C++17 header-only owner layered on
the durable `graph.hpp` and `graph_iterators.hpp` APIs. It leaves sequential
`Graph`, algorithms, and iterator signatures unchanged. Its copies share a
private `std::shared_ptr<State>`; `State` holds one `std::shared_mutex` and a
private owned `Graph`. Construction chooses either existing `Repr`.

## One-step API and exception policy

Expose node and edge insertion, removal, lookup, enumeration, property bag
getters/setters/removers, `repr`, `size`, and `snapshot`. Every public method
accepts `std::string` and `PropertyBag`/`PropertyValue` by value where those
are caller inputs, so implicit conversion and caller copies finish before
locking. No public callback is accepted under a guard. Reads use one shared
lock and return only owned values. Writes use one exclusive lock and a
transactional copy: deep-copy the current `Graph`, apply exactly one operation
to the copy, then commit through a no-throw owned-pointer swap. A `Graph::Error`,
`std::bad_alloc`, or other exception during copy/mutation leaves the shared
state byte-for-byte unchanged and is propagated with its original type. Lock
acquisition failures propagate `std::system_error`. C++ has no lock poison
state here; RAII releases guards during unwinding. The guarantee does not
cover process termination, undefined behavior, or concurrent mutation of a
caller-owned input object before its by-value copy finishes.

A successful one-step method is atomic at the owner lock boundary. A sequence
of separate calls is not a transaction. A write copies the entire graph, so
its extra time and temporary memory are O(V+E) for an adjacency list and
O(V^2) for a matrix, plus property data. This favors a simple strong exception
guarantee over write throughput; benchmark comparisons are a separate item.
The C++ standard does not promise reader/writer fairness for `shared_mutex`.

## Snapshots and iterators

`snapshot()` deep-copies one complete `Graph` under one shared lock and returns
it after guard release. A caller can run eager algorithms or
`bfs_range(snapshot, start)` / `dfs_range(snapshot, start)` on that detached
value. Convenience `ConcurrentGraph::bfs_range` and `dfs_range` first take a
snapshot and return the existing lazy range over that detached graph. They
never return an iterator or reference into live owner storage. The iterator
factory itself copies the snapshot again, so capture can cost another complete
graph copy; traversal output remains lazy and independent of later writes.
`nodes`, `edges`, and `neighbors` return owned collections with the same
independence. Both graph representations keep their existing zero-weight,
self-loop, and property semantics.
