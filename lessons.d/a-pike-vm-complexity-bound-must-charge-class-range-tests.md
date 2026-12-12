---
category: Rust
---

# A Pike VM complexity bound must charge class-range tests

A Pike VM visits at most one thread per instruction and input position, but a
character-class instruction may compare against many stored ranges or
predicates. Counting only bytecode instructions therefore understates matching
work when the pattern contains large classes. Define a weighted program size
that includes those entries, meter each comparison (or an equivalent explicit
predicate cost), and state the bound in terms of that weighted size. Keep the
class-data memory cap separate from the matching-step cap.
