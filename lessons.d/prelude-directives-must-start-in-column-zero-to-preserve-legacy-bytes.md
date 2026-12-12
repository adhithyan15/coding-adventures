---
category: Testing & coverage
---

# Prelude directives must start in column zero to preserve legacy bytes

The evidence prelude expander recognizes `//@if` and `//@endif` only when the marker begins at column zero. Indenting a new feature marker inside Rust code leaves it in the generated output as a comment, so the gated code is emitted unconditionally and can refer to helpers omitted from legacy harnesses. A blank line outside the feature gate can also change every existing generated harness even when the new helper is omitted.

Put directive markers at column zero, keep feature-only blank lines inside their gated region, and verify both sides: regenerate the opt-in fixture and run the repository-wide `gen_evidence --check` plus byte-identity compatibility tests. A focused Rust compile is not sufficient to prove old adopters stayed unchanged.
