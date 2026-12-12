---
category: Rust
---

# Rust registry predicates in tests need explicit all-lifetime argument types

The PIF axiom registry is a trait-object callback that accepts references at each
invocation. A test closure written with `_` arguments inferred one particular reference
lifetime and failed to coerce to the registry's higher-ranked callback type. Naming the
borrowed arguments (`&Name`, `&[Name]`, `&ExprStore`) makes the closure implement the
required callback for any call lifetime. Keep mutable test-builder calls in locals too:
Rust will reject nesting `b.cnst(...)` inside another `&mut self` call on `b`.
