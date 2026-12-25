## [0.26.0] — 2026-08-27 (lisp `equal?` dynamic builtin)

The default builtin registry now exposes `equal?` as the lisp-family spelling
of dynamic `Value` equality, alongside the existing `=` primitive. This lets
Twig's compile-time-interned symbol literals run through the generic VM without
a language-specific interpreter wrapper; same-name symbol IDs compare true,
distinct IDs compare false, and malformed arity returns a clean VM error.

