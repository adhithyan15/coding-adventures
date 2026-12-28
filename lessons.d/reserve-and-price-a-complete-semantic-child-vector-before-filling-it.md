---
category: Rust
---

# Reserve and price a complete semantic child vector before filling it

The initial Pomsky choice converter draft appended wide sequences with
`try_reserve_exact(1)` for each child. That can repeatedly copy an increasingly
large vector while the work ledger charges only one visit per child. A finite
node cap does not make that a linear conversion.

The shared CST already supplies each child count. Admit its lower node bound
and full logical child-slot bytes first, reserve the complete vector once,
then fill it without further allocation. Keep separate whole-tree semantic
node/storage and IR node/edge/data accounting. Source/CST admission and logical
slot budgets still do not certify exact allocator overhead or RSS.

