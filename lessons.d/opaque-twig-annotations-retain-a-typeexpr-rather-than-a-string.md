---
category: Rust
---

# Opaque Twig annotations retain a TypeExpr rather than a string

The first finite binding fixture constructed `TypeAnnotation::Opaque` from
`"Any".into()`. Compilation refused it because the payload is a structured
`TypeExpr`, not a string. The actual parser stores uppercase `Any` as
`Opaque(TypeExpr::Name("Any".into()))`.

Inspect the public enum and parser extraction before constructing an expected
annotation. Retain this compile failure as a fixture error, not a checker
semantic refusal or a passing negative control.
