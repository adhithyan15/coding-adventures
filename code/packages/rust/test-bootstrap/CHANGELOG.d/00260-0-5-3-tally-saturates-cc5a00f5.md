## 0.5.3 — the allocation tally saturates

- The counting allocator adds with `saturating_add`, so it cannot panic on
  overflow from inside the allocator.
