---
category: Rust
---

# A budget that sums what each node costs misses work that a zero repetition hides

`safex-vm` priced each node of a pattern from its children and held the root's
price to the limits. A `{0,0}` repetition multiplied an `except` block's price
by zero, but lowering still built every block, so a small pattern was accepted
and took seconds and hundreds of megabytes to compile.

The fix sums the price of every block over the whole pattern, whatever its
parents multiply it by. When a price is composed bottom-up, list the work done
once per node regardless of the parents, and budget that separately. Test it
with many copies under `{0,0}` and expect a typed refusal, not a timing.
