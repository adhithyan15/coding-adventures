## Go Eulerian trail

- Add deterministic `EulerianTrail` for both graph representations, including loop, isolate, and edge-free semantics.
- Verify all 32,768 five-node loop-inclusive topologies against independent support/degree and raw-edge route oracles, plus seeded histories, fuzzing, and a separate consumer.
