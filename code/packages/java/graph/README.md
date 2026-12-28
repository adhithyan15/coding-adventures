# graph

Native Java implementation of the graph package.

This package provides:

- `Graph` for undirected weighted graphs
- graph, node, and edge property bags for metadata
- `Traversals` for reusable BFS/DFS helpers
- graph-specific error types

`Traversals.breadthFirstIterator` and `depthFirstIterator` validate the start
node when called and return independent lazy iterators. `hasNext()` may expand
the previously returned node to prepare the next value, so sequential graph
changes made before that expansion are visible. Stable graphs retain eager
traversal order. The iterators are live views and make no thread-safety claim.

The opt-in staged JAR consumer can be run with
`bash verification/run-iterator-jar-consumer.sh`. It compiles and runs a
consumer outside the checkout using the locally built JAR only; it does not
publish the package.
