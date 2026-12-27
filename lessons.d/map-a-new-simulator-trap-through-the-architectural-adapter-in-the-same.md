---
category: Rust
---

# Map a new simulator trap through the architectural adapter in the same change

The x86 simulator shares its trap enum with the architectural adapter. Adding
a native runtime shim's language trap broke the adapter's exhaustive match,
even though the architectural adapter never calls those shims.

When extending the shared enum, update the adapter's mapping in the same
change and build the whole simulator crate. Impossible runtime-only traps
reach a typed invalid-state error in the architectural path.
