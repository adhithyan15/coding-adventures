# DT00F: Java concurrent graph property ownership

## Status and scope

This is the contract for a future opt-in `ConcurrentGraph` on the Java graph
package. The ordinary `Graph` keeps its current `Map<String, Object>` API and
shallow value behavior. Do not transplant the historical concurrent owner
wholesale: it depends on iterator and weighted-algorithm classes absent from
the edge-identity warehouse base. This spec does not claim a synchronized owner
has shipped.

The restack parent is the reviewed edge release
`warehouse/java-edge-release-main@3f035be8a34b8c36f61a5730fa3c6e6ea9dc29ed`.
Its `Graph.java` blob `3f8e8a27c1b7f82c1bd380e7542117f29c42fc23` is
byte-identical to the historical edge base
`warehouse/java-graph-edge-identity-latest-main@c00fdc99218ff1fd26fab10cd578cdd26ea6906f`.
Its property accessors copy
the outer map only; its setters and `addNode`/`addEdge` merge retain input
values. The historical `codex/java-concurrent-graph-owner` candidate
`b4913a71b7539d2ce75109b210b06413653976e6` copies input maps before a
monitor but leaves nested values shared, including those in snapshots.

## Opt-in value contract

`ConcurrentGraph` accepts null, exact JDK immutable scalar classes (`String`,
`Boolean`, `Character`, `Byte`, `Short`, `Integer`, `Long`, `Float`, `Double`,
`java.math.BigInteger`, and `java.math.BigDecimal`), and recursively nested
`Map`, `List`, and `Set` values. A nested map key must be a `String` or null.
Ingress recursively copies containers, preserves iteration order, and wraps
them with unmodifiable JDK views. Repeated acyclic aliases may be copied
separately; alias identity is not part of the API. Unsupported objects,
non-string nested map keys, and identity cycles raise
`IllegalArgumentException` before owner state changes. An identity-path set,
not a global visited set, detects cycles. A null input property map retains
the existing meaning of an empty merge. Caller collection implementations can
run code during traversal; all freezing must finish before taking the owner
monitor. The caller must not concurrently mutate an input collection during
freezing.

Each freeze call permits at most 64 container levels and 10,000 visited
values/map keys. The budget counts repeated acyclic aliases each time they are
copied, preventing exponential expansion. Exceeding either limit raises
`IllegalArgumentException` before state mutation. The helper does not reserve
an allocation proportional to an untrusted collection's advertised size.

For `setEdgeProperty(..., "weight", value)`, only the supported numeric scalar
types above are accepted, and numeric conversion finishes before taking the
monitor. The opt-in owner validates payloads before checking node/edge
existence; after validation, missing topology uses the same `NodeNotFoundError`
or `EdgeNotFoundError` as `Graph`. A rejected value cannot add an implicit node
or edge. Other single-operation mutation failures leave the owner unchanged.
The exact error precedence is part of this new owner API, not a change to
sequential `Graph`.

Ingress applies to graph/node/edge property maps and to individual property
setters. Returned outer maps and any detached `Graph` snapshot may share only
the recursively frozen values with the live owner. Those values cannot be
mutated through returned references; topology and outer property maps in a
snapshot are independent. Copied owner handles share one synchronized state;
a snapshot is not a handle. No caller conversion, collection traversal,
hashing, equality, or callback runs while the monitor is held. Reads return
owned results or deeply immutable property values; no live iterator escapes.

## Verification plan

The current bounded deliverable is a package-private freeze helper and its
focused tests. Verify recursive values against an independent tree model over
seeded replay cases, including alias reuse, cycles, unsupported values, and a
deliberately shallow-copy negative control. Run JDK 21 BUILD, a package-local
consumer where a public entry point exists, the normal validated full-tree
selector plan, boundary/corpus checks, and CI-S19. A package-private helper
alone makes no thread-safety, owner-snapshot, or external owner-consumer claim.

Before a later public `ConcurrentGraph` owner is delivered, additionally:

1. Reproduce the existing failure using a nested `ArrayList` in each of graph,
   node, and edge properties. After insertion, mutate the original list and
   separately try mutation through a returned nested list. A snapshot made
   before either change must keep its old value. Run this against a copied
   historical shallow-value implementation as an executed negative control;
   the new owner must reject unsupported/cyclic inputs and retain old state.
2. Use an independent tree-value model (not `Graph` or a second owner) for
   property operations, nulls, nested maps/lists/sets, alias reuse, edge
   weight, self-loops, NUL labels, and missing topology. Compare ordered
   snapshots after bounded seeded operation histories. Persist each seed and
   failing action sequence for replay. Include at least one deliberately
   faulty shallow-copy mutant that the model rejects.
3. Run bounded actual-thread schedules with a barrier reached by every worker,
   invocation/response stamps, and a separate staggered schedule where one
   response precedes the next invocation. Check linearizability against the
   independent model and reject an impossible recorded result. This is finite
   evidence, not a proof of race freedom or fairness.
4. Run the JDK 21 package BUILD and a noneditable external JAR consumer that
   compiles and executes graph/node/edge nested-value and detached-snapshot
   cases. Report exact test counts and artifact hash. Run the normal validated
   full-tree CI selector plan, boundary/corpus checks, and CI-S19 scan on the
   final source tree. SAT may encode a finite value/operation model; record
   solver, bounds, and result if actually run. Do not call bounded SAT a proof
   of arbitrary Java interleavings.

Do not change the ordinary `Graph` property behavior to install this contract.
