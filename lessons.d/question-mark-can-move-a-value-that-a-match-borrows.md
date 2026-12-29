---
category: Rust
---

# Question mark can move a value that a match borrows

Clippy suggested replacing an explicit match on a Rust constructor result
with `?`. The success arm used `Ok(ref mut value)` to keep the value in
its result slot across multiple calls. Applying `?` directly to the owned
result would extract the value and change the ownership strategy.

Check whether the success arm borrows before applying this suggestion.
When the borrow is intentional, a statement-local lint expectation with
a reason describes the choice and catches a stale expectation later.
