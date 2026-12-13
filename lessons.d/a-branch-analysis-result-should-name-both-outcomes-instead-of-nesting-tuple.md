---
category: Rust
---

# A branch analysis result should name both outcomes instead of nesting tuple types

Clippy's `type_complexity` catches the shape `Option<(Vec<(Name, Fact)>,
Vec<(Name, Fact)>)>`. Give the branch fact vector and true/false pair named
aliases or a struct, so call sites communicate which outcome each collection
represents and strict lint builds pass without suppressions.
