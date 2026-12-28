## Go cycle detection with empty labels

- Fix `HasCycle` parent tracking so the empty-string node label cannot hide a self-loop and remains a valid parent for acyclic edges.
- Add raw-edge DSU model checks over every loop-inclusive five-node topology in both representations and insertion orders, seeded histories, bounded fuzz, and an external consumer.
