# ADL-004a.3a in-memory shared proof helpers

Adds `generate_proof_helpers` for the exact caller-supplied prefix, emitting three unsigned
proof-side theorems with bounded import validation. The producer has no CLI or committed proof
fixture. Tests pin its bytes and check theorem types, reader behavior, import order, and empty
assumption footprints; the lemmas do not prove universal Nat equality reflection or complete
ADL-004a/G-M1.
