# Changelog

## 0.1.0

- Document the implementation-specific 10,000,000-unit normalization budget
  and distinguish it from HOS03 whole-envelope structural limits.

- Capture and bound profile IDs at machine creation so later caller mutation cannot change event or snapshot identity.
- Count the complete serialized snapshot envelope against HOS03 JSON node/depth bounds and reject over-limit candidate snapshots before committing a transition.

- Accept the HOS03 synthesized `clock.tick` as an idle transition in both
  virtual I/O profiles without changing profile state or virtual time.
- Keep `virtual-completion-v1` descriptor records in their specified `{id}`
  form across snapshots, restore, and subsequent transitions.
- Add a Go HOS03 event machine with deterministic profile transitions,
  bounded virtual stepping, JSON snapshots, restore, and replay.
- Implement fixture-compatible synthetic batch and protected message scheduler
  profiles, with shared-fixture conformance in an external verifier.
