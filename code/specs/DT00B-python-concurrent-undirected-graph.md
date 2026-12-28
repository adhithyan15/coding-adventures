# DT00B — Concurrent Python undirected graph profile

## Purpose and boundary

This profile specifies an opt-in synchronized owner for the Python DT00 graph.
The existing `Graph` and module-level algorithms remain unchanged and
unsynchronized. It does not change shared DT00 or the TypeScript practice
track.

The public type is `graph.concurrent.ConcurrentGraph`. Construction takes
the same `GraphRepr` value as `Graph` and creates one private `Graph` plus one
non-reentrant `threading.Lock`. The owner exposes a small node and edge API,
one-step reads, scalar property operations, and `snapshot()`. Its surface is
`add_node`, `remove_node`, `has_node`, `nodes`, `add_edge`, `remove_edge`,
`has_edge`, `edge_weight`, `edges`, the graph/node/edge property
getters/setters/removers, and `snapshot`. It omits graph traversals and
algorithms. It never returns the owned `Graph` or its mutable backing storage.
Multi-step algorithms must receive a detached snapshot; no algorithm may
traverse the live owner through separately locked reads.

## Supported values and ownership

Node IDs are exact built-in `str` values. This deliberately narrower opt-in
domain gives dictionary keys immutable equality, hashing, and representation
without allowing a caller-defined `__hash__`, `__eq__`, or `__repr__` to run
inside the lock.

Property maps are exact built-in `dict` values with exact `str` keys and exact
immutable scalar values: `str`, `int`, `float`, `bool`, or `None`. Values are
shallow-copied because these exact built-in scalars are immutable. A caller
must not mutate an input dictionary until the method returns; the owner retains
no reference to that dictionary. No list, tuple, nested dictionary, custom
scalar, callback, or other reference-bearing property value is accepted.

Property setter values and keys use the same exact built-in scalar and `str`
rules. Returned property maps are independent dictionaries. A setter validates
and copies its inputs before taking the lock, then invokes the sequential
operation under the lock; invalid profile values never partially mutate the
graph.

Weights accepted by the wrapper are exact built-in `int` or `float` values;
`bool` is excluded. `add_edge` passes the supplied value through unchanged, as
the sequential API does. Setting the canonical `weight` property uses the
sequential API's float conversion while holding the lock. The value is already
an exact built-in number, so this invokes no caller-defined numeric method.
Conversion failure occurs before mutation. These checks do not reject finite
negative, NaN, or infinite numeric values.

The wrapper accepts exact built-in `str` node IDs, so `True`, `1`, and `1.0`
are outside its node domain. Its keys therefore cannot alias those values in
the underlying dictionary. The sequential graph's broader key behavior is
unchanged.

## Synchronization and snapshot

Each mutation and one-step read holds the same lock for its complete operation.
Input node, weight, and property validation plus input-map copying happen before
locking. Invalid wrapper inputs fail before any graph mutation. The wrapper
does not accept user callbacks, comparators, iterators, or custom node/property
objects, and it never calls user code while holding the lock.

`snapshot()` holds the lock only while it creates a detached `Graph` with the
same representation. It copies the adjacency-list inner maps, or the matrix
node list, index, every matrix row, and the `_present` edge-presence sidecar,
plus graph, node, and edge property maps. This exact backing-state copy
preserves current representation behavior
for zero-weight edges and self-loops; rebuilding from `edges()` would not,
because the matrix representation omits zero-weight edges and diagonal entries
from that view.

The returned `Graph` is independently mutable by its receiver, but is not
synchronized for concurrent use by multiple snapshot receivers. Each snapshot
call returns a new detached value; later owner writes cannot change an earlier
snapshot, and snapshot mutations cannot affect the owner. Use the existing
module-level algorithms with the snapshot after the lock is released. Iteration
over `snapshot.edges()` likewise traverses a detached immutable `frozenset`.

Assignment aliases the same Python owner. `copy.copy(owner)` returns that same
handle. `copy.deepcopy(owner)` raises `TypeError`; deep-copying live mutable
state is not part of the concurrent API.

## Weight and error compatibility

This owner preserves DT00's Python weight-storage profile. `add_edge` and
canonical weight-property updates continue to store numeric negative and
non-finite values; the wrapper does not move shortest-path validation to
mutation time. Calling `shortest_path` on a snapshot therefore retains the
existing whole-graph finite, nonnegative binary64 preflight, including its
precedence over same-node and missing-endpoint shortcuts. Minimum spanning tree
continues to support finite negative weights.

For valid input, one-step methods preserve the sequential `Graph` result and
exception behavior. Existing matrix zero-weight and self-loop behavior is
preserved, not normalized by snapshotting.

## Verification requirements

Tests exercise both representations and include:

- deterministic barrier/event schedules for one atomic edge insertion carrying
  metadata; separate calls are not promised to form one transaction;
- repeated readers and one writer checking that every detached snapshot has
  symmetric adjacency and complete property state;
- snapshot isolation after owner writes and after mutations to the snapshot;
- caller input-map and returned-map isolation, plus rejection of custom nodes,
  custom mappings, and mutable property values before mutation;
- exact-string rejection, including `str` subclasses; nested property-bag
  detachment; matrix zero-weight/diagonal backing-state snapshot fidelity;
- `copy.copy` aliasing and the explicit `deepcopy` failure;
- bounded operation histories checked against a sequential model while
  preserving the real-time order of non-overlapping calls;
- bounded, replayable fuzz inputs that exercise the same model checks without
  adding runtime package dependencies.

The race-free claim is supported by explicit lock-boundary tests and controlled
thread schedules, not by CPython's GIL. Tests run under the repository-pinned
Python 3.13.17; a free-threaded interpreter is optional additional evidence.
