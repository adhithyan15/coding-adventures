---
category: Rust
---

# Bounds guards added to satisfy indexing_slicing become branches no test can take; iterate with zip and skip/take instead

Turning `a[i] = x` into `if let Some(slot) = a.get_mut(i)` for an in-range `i` satisfies the lint but adds a branch whose other side never runs; in `image-codec-jpeg` that took branch coverage from 99% to 93.7%. Write the loop so there is nothing to check: `for (slot, value) in a.iter_mut().zip(values)`, `a.iter_mut().skip(start).take(8)`, or merge the guard with a check that real input can fail.
