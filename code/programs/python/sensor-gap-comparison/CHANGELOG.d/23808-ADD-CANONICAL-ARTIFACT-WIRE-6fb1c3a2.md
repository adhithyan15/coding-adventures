## ADD CANONICAL ARTIFACT WIRE SEAM

Add a pure canonical JSON encoder and bounded reader with independent SHA-256
verification, plus owned synthetic tests for determinism, duplicate keys,
invalid values, canonical spelling, and the 32 KiB boundary. Semantic
checkpoint export, provenance, replay, and installed command bindings remain
pending; this change does not complete issue #23808.
