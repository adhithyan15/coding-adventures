---
category: Rust
---

# Keep const-generic device test helpers behind a concrete fixture type

A test helper originally accepted the concrete `Device` alias, which also let
Rust infer the const-generic handle capacity at each constructor. Generalizing
that helper to every `MAX_HANDLES` value removed that inference context from
existing tests, so their `BoardVmDevice::new` calls no longer compiled.

Keep the common helper tied to the standard fixture alias. For a one-off
capacity-boundary test, call the generic device's method directly instead of
making all fixture construction generic.
