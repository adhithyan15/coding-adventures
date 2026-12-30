## Go bipartite predicate

- Add `IsBipartite` for whole-graph two-color testing on adjacency-list and adjacency-matrix graphs. It treats empty and isolated graphs as bipartite, rejects self-loops and odd cycles in any component, and ignores weights.
- Verify all 32,768 loop-inclusive five-node topologies for both representations against independent color-assignment enumeration, plus seeded mutation histories, native fuzz, and a separate consumer.
