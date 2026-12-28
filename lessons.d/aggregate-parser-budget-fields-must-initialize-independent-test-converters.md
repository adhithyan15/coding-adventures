---
category: Rust
---

# Aggregate parser budget fields must initialize independent test converters

Adding an aggregate character-class counter initialized the shipping converter
but missed two direct constructors in its independent malformed-tree tests.
The first package test build correctly refused to compile with missing fields.

Search every constructor when adding a parser budget field, including owned
test fixtures. Initialize each independent converter at zero rather than
removing its direct tests or replacing the aggregate with a per-group reset.
