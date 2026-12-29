# graph

Native Java implementation of the graph package.

This package provides:

- `Graph` for undirected weighted graphs
- graph, node, and edge property bags for metadata
- `Traversals` for reusable BFS/DFS helpers
- graph-specific error types
- `ConcurrentGraph` for an opt-in synchronized owner with copied handles and
  detached snapshots

## Edge identity

An undirected edge is identified by its two complete node labels, regardless
of endpoint order. Labels may contain a NUL character; distinct pairs still
have independent weights and property bags. For example:

```java
Graph graph = new Graph();
graph.addEdge("a", "b\0c", 2.0, Map.of("tag", "first"));
graph.addEdge("a\0b", "c", 3.0, Map.of("tag", "second"));
// Both distinct edges appear in graph.edges().
```

`edges()` returns each undirected edge once. Property reads, writes, and edge
removal accept either endpoint order. Property maps returned to callers are
unmodifiable copies of the map; their contained values are not deep-copied.

## Synchronized owner

`ConcurrentGraph` wraps the current `Graph` primitives. Its copied handles
share one state, so a write through either handle is visible to both. A
snapshot is an independent mutable `Graph`; traversal methods use one such
snapshot so the whole traversal sees one graph version.

```java
ConcurrentGraph owner = new ConcurrentGraph();
owner.addEdge("a", "b", 2.0, Map.of("tag", List.of("path")));
ConcurrentGraph workerHandle = owner.copyHandle();
Graph before = owner.snapshot();
workerHandle.addNode("c");
// owner.hasNode("c") is true; before.hasNode("c") is false.
```

Property input accepts null and built-in immutable scalars plus recursively
nested maps, lists, and sets. It copies and freezes these values before taking
the owner monitor; unsupported, cyclic, overly deep, and overly wide values
raise `IllegalArgumentException`. The caller must keep an input collection
stable while it is being copied. Null node labels are rejected. A null
property map means an empty merge; property keys may be null.

Every write clones the current graph and publishes the candidate after the
operation succeeds. This gives an atomic single-operation boundary and
detached snapshots, with O(V+E+P) copying for each write or snapshot (P is
the total number of outer property entries). Frozen nested values are shared;
input freezing has its separate DT00F visit bound. The monitor
serializes concurrent operations; this implementation makes no lock fairness
or hardware-cache performance promise. See
[DT00G](../../../specs/DT00G-java-concurrent-graph-owner.md) and its
[bounded verification receipt](../../../specs/DS-GRAPH-JAVA-CONCURRENT-OWNER-VERIFICATION.md).

After building the JAR, the package-owned external consumer check copies it
into a temporary directory, compiles with JDK 21 warnings as errors, and runs
against only that copied JAR:

```bash
JAVA_HOME=/path/to/jdk21 bash verification/check-external-consumer.sh gradle-build/libs/graph-0.1.0.jar
```
