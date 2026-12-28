## Go minimum spanning tree finite weight precondition

- Validate all stored edge weights before the tree shortcut and connectivity check, including loops and edges that Kruskal would not select. Reject NaN and both infinities while retaining finite negative weights and the connected-only API.
- Reuse the forest storage validator and verify both representations with independent finite subset enumeration, seeded histories, bounded fuzz and a separate consumer.
