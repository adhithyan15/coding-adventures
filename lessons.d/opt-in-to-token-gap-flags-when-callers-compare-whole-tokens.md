---
category: TypeScript / JavaScript
---

# Opt in to token gap flags when callers compare whole tokens

The first TypeScript F11 implementation added gap flags to every grammar-driven
token stream. The lexer BUILD caught this in the comparisons with the
hand-written lexer. Spaces were already skipped consistently, but the new
optional field changed the objects even where callers only used the existing
token interface.

Enable the flags with `preserveTokenGaps` at entry points that evaluate
adjacency predicates. Test both the default token shape and gap collection
when enabled, including snapshots and token replacement.
