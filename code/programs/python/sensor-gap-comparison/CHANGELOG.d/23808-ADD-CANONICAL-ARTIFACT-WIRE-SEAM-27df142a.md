## ADD CANONICAL ARTIFACT WIRE SEAM

Add a pure canonical JSON encoder and bounded reader with independent SHA-256
verification. Canonical bytes are emitted into a capped buffer, and a bounded
structural scan checks nesting, collection counts, string tokens, and number
tokens before JSON construction. Owned synthetic tests cover deterministic
UTF-8 and numeric spelling, escaped delimiters, bounds, duplicate keys,
invalid values, canonical spelling, and the 32 KiB boundary. Semantic
checkpoint export, provenance, replay, and installed command bindings remain
pending; this change does not complete issue #23808.
